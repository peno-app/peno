//! End-to-end (headless): open folder -> new session -> streaming reply -> permission
//! approval -> deny -> stop, plus the Pi provider flow. `tests/fixtures/fake-claude.py`
//! and `tests/fixtures/fake-pi.py` stand in for the real CLIs.

use std::path::PathBuf;
use std::sync::Mutex;

use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::{DialogAnswer, DragOptions, Headless};

use nsh_app_native_agent_ide::App;

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn fake_claude() -> PathBuf {
    fixture("fake-claude.py")
}

fn fake_pi() -> PathBuf {
    fixture("fake-pi.py")
}

fn fake_codex() -> PathBuf {
    fixture("fake-codex.py")
}

fn fake_qoder() -> PathBuf {
    fixture("fake-qoder.py")
}

fn fake_codebuddy() -> PathBuf {
    fixture("fake-codebuddy.py")
}

fn start_app(tag: &str) -> (Headless, PathBuf, PathBuf) {
    start_app_with_os(tag, None)
}

fn start_app_with_os(
    tag: &str,
    os: Option<nsh_core::platform::Os>,
) -> (Headless, PathBuf, PathBuf) {
    let log = std::env::temp_dir().join(format!("nsh-agent-ide-{tag}-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log);
    // SAFETY: tests run serially (ENV_LOCK); no other thread in this process reads the environment.
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::set_var("NSH_PI_BIN", fake_pi());
        std::env::set_var("NSH_CODEX_BIN", fake_codex());
        std::env::set_var("NSH_QODER_BIN", fake_qoder());
        std::env::set_var("NSH_CODEBUDDY_BIN", fake_codebuddy());
        std::env::set_var("NSH_AGENT_IDE_NO_STATE", "1");
        std::env::set_var("NSH_FAKE_CLAUDE_LOG", &log);
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
        std::env::remove_var("NSH_FAKE_ACP_LOG");
        std::env::remove_var("NSH_FAKE_TITLE_FAIL");
        std::env::remove_var("NSH_FAKE_CLAUDE_FIRST_DELAY");
        std::env::remove_var("NSH_CLAUDE_BIN_UNUSED");
    }
    let project =
        std::env::temp_dir().join(format!("nsh-agent-ide-proj-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
    config.viewport = Size {
        width: px(1180.0),
        height: px(780.0),
    };
    if let Some(os) = os {
        config.environment.os = os;
    }
    let mut app = Headless::start(config).expect("start headless app");
    app.on_pick_paths(vec![project.clone()]).unwrap();
    (app, project, log)
}

fn input_selector() -> &'static str {
    "id:composer-input"
}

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
    assert!(
        texts.iter().any(|t| *t == "hello"),
        "user message: {texts:?}"
    );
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
        first.contains("\"--permission-mode\"") && first.contains("\"default\""),
        "default ask permission mode: {first}"
    );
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

    // 1) Allow once. The default permission mode is Ask for approval;
    //    canceling the Full access confirmation keeps it.
    app.wait_for("Permissions: Ask for approval ▾").unwrap();
    app.press("id:permission-select").unwrap();
    app.wait_for("Full access").unwrap();
    app.press("id:permission-option-full-access").unwrap();
    app.wait_for("Permissions: Ask for approval ▾").unwrap();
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

    // 2) Deny: in a new session
    app.press("id:workspace-new-session-0").unwrap();
    app.wait_for("New Session").unwrap();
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
    let data_dir = std::env::temp_dir().join(format!("nsh-agent-ide-data-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let log1 =
        std::env::temp_dir().join(format!("nsh-agent-ide-resume1-{}.log", std::process::id()));
    let log2 =
        std::env::temp_dir().join(format!("nsh-agent-ide-resume2-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log1);
    let _ = std::fs::remove_file(&log2);
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::remove_var("NSH_AGENT_IDE_NO_STATE");
        std::env::set_var("NSH_FAKE_CLAUDE_LOG", &log1);
    }
    let start = |log: &PathBuf| {
        unsafe {
            std::env::set_var("NSH_FAKE_CLAUDE_LOG", log);
        }
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
        config.viewport = Size {
            width: px(1180.0),
            height: px(780.0),
        };
        config.data_dir = Some(data_dir.clone());
        Headless::start(config).expect("start headless app")
    };

    // First run: open the folder, send a message, wait for the turn to end.
    {
        let mut app = start(&log1);
        app.on_pick_paths(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        app.press("id:model-select").unwrap();
        app.wait_for("Sonnet").unwrap();
        app.press("Sonnet").unwrap();
        app.wait_for("Model: Sonnet").unwrap();
        app.press("id:effort-select").unwrap();
        app.wait_for("High").unwrap();
        app.press("id:effort-option-high").unwrap();
        app.wait_for("Thinking: High ▾").unwrap();
        app.on_dialog(|_| DialogAnswer::Press("Enable Full access".into()));
        app.press("id:permission-select").unwrap();
        app.wait_for("Full access").unwrap();
        app.press("id:permission-option-full-access").unwrap();
        app.wait_for("Permissions: Full access ▾").unwrap();
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake claude.").unwrap();
        app.wait_for("Idle · $0.001").unwrap();
    }
    let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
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
        let mut app = start(&log2);
        app.wait_for("Hello").unwrap();
        app.wait_for("Model: Sonnet").unwrap();
        app.wait_for("Thinking: High ▾").unwrap();
        app.wait_for("Permissions: Full access ▾").unwrap();
        assert!(
            !app.screen()
                .texts()
                .iter()
                .any(|t| *t == "Session 11111111"),
            "restored title should be the seeded one: {:?}",
            app.screen().texts()
        );
        app.type_text(input_selector(), "hello again").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake claude.").unwrap();
    }
    let logged = std::fs::read_to_string(&log2).unwrap_or_default();
    let first = logged.lines().next().unwrap_or("");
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
        logged
            .lines()
            .any(|line| line.contains("\"control\": \"set_model\"") && line.contains("sonnet")),
        "resume set_model: {logged}"
    );
    let _ = std::fs::remove_dir_all(&data_dir);
}

// --- Pi provider -----------------------------------------------------------

static PI_SESSION_ID: &str = "22222222-3333-4444-8555-666666666666";

fn pi_log(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("nsh-agent-ide-{tag}-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&path);
    unsafe {
        std::env::set_var("NSH_FAKE_PI_LOG", &path);
    }
    path
}

#[test]
fn pi_provider_chats_runs_tools_and_stops() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("pi");
    let log = pi_log("pi-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // Pick Pi in the composer before the first message.
    app.press("id:agent-select").unwrap();
    app.press("id:agent-option-pi").unwrap();
    assert!(app.screen().texts().iter().any(|t| t.contains("Agent: Pi")));
    assert!(
        app.screen()
            .texts()
            .iter()
            .all(|t| !t.contains("Permissions:")),
        "Pi has no approval protocol, so no permission selector: {:?}",
        app.screen().texts()
    );

    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake pi.").unwrap();
    app.wait_for("Idle · $0.001").unwrap();
    // The agent is locked once the first message is sent.
    app.wait_for_gone("id:agent-select", std::time::Duration::from_secs(2))
        .unwrap();

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    let first = logged.lines().next().unwrap_or("");
    assert!(first.contains("\"--mode\", \"rpc\""), "pi argv: {first}");
    assert!(
        !first.contains("--session"),
        "new session must not resume: {first}"
    );

    // Models of the agent can be picked (and switched mid-session).
    app.press("id:model-select").unwrap();
    app.wait_for("Fake Pi Two").unwrap();
    app.press("model-option-fake/fake-pi-two").unwrap();
    app.wait_for("Model: Fake Pi Two").unwrap();
    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("\"set_model\"") && logged.contains("\"fake-pi-two\""),
        "pi set_model log: {logged}"
    );

    // Tool call + result render as a card and the follow-up text arrives.
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Created note.txt.").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts.iter().any(|t| *t == "Wrote note.txt"),
        "tool row: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.starts_with("Thought for")),
        "thinking row shows duration: {texts:?}"
    );
    // Tool rows stay collapsed until pressed, then reveal their output block.
    app.press("Wrote note.txt").unwrap();
    app.wait_for("File created: note.txt").unwrap();

    // Stop a slow turn: Pi receives `abort` and the turn settles as interrupted.
    app.type_text(input_selector(), "slow hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Stop").unwrap();
    app.press("Stop").unwrap();
    app.wait_for("Stopped").unwrap();
    app.wait_for("Send").unwrap();
}

#[test]
fn pi_session_persists_and_resumes_with_session_flag() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir =
        std::env::temp_dir().join(format!("nsh-agent-ide-pi-data-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log1 = std::env::temp_dir().join(format!("nsh-agent-ide-pi-r1-{}.log", std::process::id()));
    let log2 = std::env::temp_dir().join(format!("nsh-agent-ide-pi-r2-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log1);
    let _ = std::fs::remove_file(&log2);
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::set_var("NSH_PI_BIN", fake_pi());
        std::env::set_var("NSH_CODEX_BIN", fake_codex());
        std::env::set_var("NSH_QODER_BIN", fake_qoder());
        std::env::set_var("NSH_CODEBUDDY_BIN", fake_codebuddy());
        std::env::remove_var("NSH_AGENT_IDE_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
    }
    let start = |log: &PathBuf| {
        unsafe {
            std::env::set_var("NSH_FAKE_PI_LOG", log);
        }
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
        config.viewport = Size {
            width: px(1180.0),
            height: px(780.0),
        };
        config.data_dir = Some(data_dir.clone());
        Headless::start(config).expect("start headless app")
    };

    // First run: pick Pi, create a session, chat.
    {
        let mut app = start(&log1);
        app.on_pick_paths(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        app.press("id:agent-select").unwrap();
        app.press("id:agent-option-pi").unwrap();
        app.press("id:model-select").unwrap();
        app.wait_for("Fake Pi Two").unwrap();
        app.press("model-option-fake/fake-pi-two").unwrap();
        app.wait_for("Model: Fake Pi Two").unwrap();
        app.wait_for("Thinking: Medium ▾").unwrap();
        app.press("id:effort-select").unwrap();
        app.wait_for("High").unwrap();
        app.press("id:effort-option-high").unwrap();
        app.wait_for("Thinking: High ▾").unwrap();
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake pi.").unwrap();
        app.wait_for("Idle · $0.001").unwrap();
    }
    let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
    assert!(state.contains(PI_SESSION_ID), "{state}");
    assert!(state.contains("\"provider\": \"pi\""), "{state}");
    assert!(state.contains("\"title\": \"Hello\""), "{state}");
    assert!(state.contains("\"title_source\": \"auto\""), "{state}");
    assert!(state.contains("\"effort\": \"high\""), "{state}");
    assert!(state.contains("\"id\": \"fake-pi-two\""), "{state}");

    // Second run: same data dir restores the Pi session; next send uses --session <id>.
    {
        let mut app = start(&log2);
        app.wait_for("Hello").unwrap();
        app.wait_for("Model: Fake Pi Two").unwrap();
        app.wait_for("Thinking: High ▾").unwrap();
        app.type_text(input_selector(), "hello again").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake pi.").unwrap();
    }
    let logged = std::fs::read_to_string(&log2).unwrap_or_default();
    let first = logged.lines().next().unwrap_or("");
    assert!(
        first.contains("--session") && first.contains(PI_SESSION_ID),
        "resume argv: {first}"
    );
    assert!(
        logged.contains("\"set_model\"") && logged.contains("fake-pi-two"),
        "resume set_model: {logged}"
    );
    assert!(
        logged.contains("\"set_thinking_level\"") && logged.contains("\"high\""),
        "resume thinking level: {logged}"
    );
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn model_selector_lists_and_switches_models_mid_session() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, log) = start_app("models");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // The new session starts on Claude Code and offers no switch after the first message.
    assert!(
        app.screen()
            .texts()
            .iter()
            .any(|t| t.contains("Agent: Claude Code"))
    );

    // Open the model menu: loads the catalog from the CLI.
    app.press("id:model-select").unwrap();
    app.wait_for("Sonnet").unwrap();
    app.press("Sonnet").unwrap();
    app.wait_for("Model: Sonnet").unwrap();

    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for("Idle · $0.001").unwrap();
    app.wait_for_gone("id:agent-select", std::time::Duration::from_secs(2))
        .unwrap();

    // Switch mid-session.
    app.press("id:model-select").unwrap();
    app.wait_for("Haiku").unwrap();
    app.press("Haiku").unwrap();
    app.wait_for("Model: Haiku").unwrap();

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged
            .lines()
            .any(|line| line.contains("\"set_model\"") && line.contains("\"sonnet\"")),
        "claude set_model sonnet log: {logged}"
    );
    assert!(
        logged
            .lines()
            .any(|line| line.contains("\"set_model\"") && line.contains("\"haiku\"")),
        "claude set_model haiku log: {logged}"
    );
}

// --- Codex provider ---------------------------------------------------------

static CODEX_THREAD_ID: &str = "33333333-4444-4555-8666-777777777777";

fn codex_log(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("nsh-agent-ide-{tag}-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&path);
    unsafe {
        std::env::set_var("NSH_FAKE_CODEX_LOG", &path);
    }
    path
}

#[test]
fn codex_provider_chats_approves_switches_models_and_stops() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("codex");
    let log = codex_log("codex-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // Pick Codex in the composer before the first message.
    app.press("id:agent-select").unwrap();
    app.press("id:agent-option-codex").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .any(|t| t.contains("Agent: Codex"))
    );
    app.wait_for("Permissions: Ask for approval ▾").unwrap();

    // Model catalog and switching before the first message.
    app.press("id:model-select").unwrap();
    app.wait_for("Fake Codex Two").unwrap();
    app.press("model-option-fake-codex-two").unwrap();
    app.wait_for("Model: Fake Codex Two").unwrap();

    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake codex.").unwrap();
    app.wait_for("Idle").unwrap();
    app.wait_for_gone("id:agent-select", std::time::Duration::from_secs(2))
        .unwrap();

    // Approval flow: shell tool card + approval bar, then allow.
    app.type_text(input_selector(), "please write note")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Approval required").unwrap();
    app.wait_for("shell").unwrap();
    app.press("Allow Once").unwrap();
    app.wait_for("Created note.txt.").unwrap();
    app.wait_for("Send").unwrap();

    // Full access: the next spawn resumes with danger-full-access and
    // approval requests are accepted without showing the bar.
    app.on_dialog(|_| DialogAnswer::Press("Enable Full access".into()));
    app.press("id:permission-select").unwrap();
    app.wait_for("Full access").unwrap();
    app.press("id:permission-option-full-access").unwrap();
    app.wait_for("Permissions: Full access ▾").unwrap();
    app.type_text(input_selector(), "please write note again")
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

    // Stop a slow turn: Codex receives turn/interrupt and settles as interrupted.
    app.type_text(input_selector(), "slow hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Stop").unwrap();
    app.press("Stop").unwrap();
    app.wait_for("Stopped").unwrap();
    app.wait_for("Send").unwrap();

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    let first = logged.lines().next().unwrap_or("");
    assert!(first.contains("app-server"), "codex argv: {first}");
    assert!(
        logged.contains("\"thread/start\""),
        "thread/start: {logged}"
    );
    assert!(
        logged.lines().any(|line| line.contains("\"thread/start\"")
            && line.contains("\"approvalPolicy\": \"on-request\"")
            && line.contains("\"sandbox\": \"read-only\"")
            && line.contains("\"approvalsReviewer\": \"user\"")),
        "ask permission policy: {logged}"
    );
    assert!(
        logged.lines().any(|line| line.contains("\"thread/resume\"")
            && line.contains("\"approvalPolicy\": \"never\"")
            && line.contains("\"sandbox\": \"danger-full-access\"")),
        "full access permission policy: {logged}"
    );
    assert!(
        logged
            .lines()
            .any(|line| line.contains("\"turn/start\"") && line.contains("fake-codex-two")),
        "turn/start with model: {logged}"
    );
    assert!(
        logged.lines().any(|line| line.contains("\"accept\"")),
        "approval accepted: {logged}"
    );
    assert!(
        logged.contains("turn/interrupt"),
        "interrupt request: {logged}"
    );
}

#[test]
fn codex_session_persists_and_resumes_with_thread_resume() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir =
        std::env::temp_dir().join(format!("nsh-agent-ide-codex-data-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log1 =
        std::env::temp_dir().join(format!("nsh-agent-ide-codex-r1-{}.log", std::process::id()));
    let log2 =
        std::env::temp_dir().join(format!("nsh-agent-ide-codex-r2-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log1);
    let _ = std::fs::remove_file(&log2);
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::set_var("NSH_PI_BIN", fake_pi());
        std::env::set_var("NSH_CODEX_BIN", fake_codex());
        std::env::set_var("NSH_QODER_BIN", fake_qoder());
        std::env::set_var("NSH_CODEBUDDY_BIN", fake_codebuddy());
        std::env::remove_var("NSH_AGENT_IDE_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
    }
    let start = |log: &PathBuf| {
        unsafe {
            std::env::set_var("NSH_FAKE_CODEX_LOG", log);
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
        app.on_pick_paths(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        app.press("id:agent-select").unwrap();
        app.press("id:agent-option-codex").unwrap();
        app.press("id:model-select").unwrap();
        app.wait_for("Fake Codex Two").unwrap();
        app.press("model-option-fake-codex-two").unwrap();
        app.wait_for("Model: Fake Codex Two").unwrap();
        app.wait_for("Thinking: Default ▾").unwrap();
        app.press("id:effort-select").unwrap();
        app.wait_for("High").unwrap();
        app.press("id:effort-option-high").unwrap();
        app.wait_for("Thinking: High ▾").unwrap();
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake codex.").unwrap();
        app.wait_for("Idle").unwrap();
    }
    let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
    assert!(state.contains(CODEX_THREAD_ID), "{state}");
    assert!(state.contains("\"provider\": \"codex\""), "{state}");
    assert!(state.contains("\"title\": \"Hello\""), "{state}");
    assert!(state.contains("\"title_source\": \"auto\""), "{state}");
    assert!(state.contains("\"effort\": \"high\""), "{state}");
    assert!(state.contains("\"id\": \"fake-codex-two\""), "{state}");

    {
        let mut app = start(&log2);
        app.wait_for("Hello").unwrap();
        app.wait_for("Model: Fake Codex Two").unwrap();
        app.wait_for("Thinking: High ▾").unwrap();
        app.type_text(input_selector(), "hello again").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake codex.").unwrap();
        app.wait_for("Idle").unwrap();
    }
    let logged = std::fs::read_to_string(&log2).unwrap_or_default();
    assert!(
        logged
            .lines()
            .any(|line| line.contains("\"thread/resume\"") && line.contains(CODEX_THREAD_ID)),
        "thread/resume: {logged}"
    );
    assert!(
        logged.lines().any(|line| line.contains("\"turn/start\"")
            && line.contains("fake-codex-two")
            && line.contains("\"high\"")),
        "resume turn/start model and effort: {logged}"
    );
    let _ = std::fs::remove_dir_all(&data_dir);
}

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

    // New Session (Cmd+N) appends and selects another session.
    app.press_key("cmd+n").unwrap();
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

#[test]
fn mobile_test_is_opt_in_and_reports_an_invalid_address() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _, _) = start_app("mobile-test");
    app.press("id:settings-open").unwrap();
    app.press("id:settings-nav-mobile").unwrap();
    app.wait_for_gone("id:desktop-probe-start", std::time::Duration::from_secs(2))
        .unwrap();
    app.press("id:desktop-diagnostics").unwrap();
    app.clear("id:desktop-relay-url").unwrap();
    app.type_text("id:desktop-relay-url", "http://localhost")
        .unwrap();
    app.press("id:desktop-probe-start").unwrap();
    app.wait_for("Use wss://host/v1/ws, or ws:// for local testing only.")
        .unwrap();
    app.wait_for("id:desktop-probe-start").unwrap();
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires relayd on localhost:8080 and the mobile development app installed in the selected simulator"]
fn mobile_test_with_ios_simulator() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let udid = std::env::var("NSH_TEST_SIMULATOR")
        .expect("Set NSH_TEST_SIMULATOR to a booted simulator UDID");
    let (mut app, _, _) = start_app("mobile-ios");
    app.press("id:settings-open").unwrap();
    app.press("id:settings-nav-mobile").unwrap();
    app.press("id:desktop-diagnostics").unwrap();
    app.press("id:desktop-probe-start").unwrap();
    app.wait_for("id:desktop-probe-copy").unwrap();
    let screen = app.screen();
    let ticket = screen
        .texts()
        .into_iter()
        .find(|s| s.starts_with("test1:"))
        .expect("test invitation");
    // Keep the single-use invitation off argv, the system clipboard and test logs.
    let launched = std::process::Command::new("xcrun")
        .args([
            "simctl",
            "launch",
            "--terminate-running-process",
            &udid,
            "com.example.nativeagentmobile",
            "-AppleLanguages",
            "(zh-Hans)",
            "-AppleLocale",
            "zh_CN",
        ])
        .env("SIMCTL_CHILD_NSH_RELAY_TEST_INVITATION", ticket)
        .status()
        .unwrap();
    assert!(launched.success());
    // Don't print a screen dump containing an unconsumed invitation on timeout.
    assert!(
        app.wait_for_within(
            "Phone round trip passed",
            std::time::Duration::from_secs(45)
        )
        .is_ok()
    );
    assert!(!app.screen().texts().iter().any(|s| s.starts_with("test1:")));
}

#[test]
#[ignore = "requires local relayd on 127.0.0.1:8080"]
fn mobile_sessions_share_a_workspace_and_stream_a_fake_agent_reply() {
    use nsh_app_native_agent_mobile::App as Phone;
    use std::time::Duration;
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut desktop, _, _) = start_app("mobile-sessions");
    desktop.wait_for("Open Folder").unwrap();
    desktop.press("Open Folder").unwrap();
    desktop.wait_for("New Session").unwrap();
    desktop
        .type_text(input_selector(), "desktop question")
        .unwrap();
    desktop.submit(input_selector()).unwrap();
    desktop.wait_for("Received: desktop question").unwrap();
    desktop.press("id:settings-open").unwrap();
    desktop.press("id:settings-nav-mobile").unwrap();
    desktop.press("id:share-start").unwrap();
    desktop.wait_for("id:share-copy").unwrap();
    desktop.press("id:share-copy").unwrap();
    let ticket = desktop
        .screen()
        .clipboard()
        .expect("session invitation")
        .to_owned();
    assert!(ticket.starts_with("chat1:"));
    let mut phone =
        Headless::start(EngineConfig::new(nsh_testing::windowed_root::<Phone>())).unwrap();
    phone.wait_for("id:chat-invite").unwrap();
    phone.set_clipboard(Some(ticket));
    phone.press("id:chat-paste").unwrap();
    phone.press("id:chat-connect").unwrap();
    phone.wait_for("id:chat-confirm").unwrap();
    desktop.wait_for("id:share-allow").unwrap();
    let desktop_screen = desktop.screen();
    let sas = desktop_screen
        .texts()
        .into_iter()
        .find(|s| {
            s.len() == 9
                && s.as_bytes()[4] == b' '
                && s.replace(' ', "").bytes().all(|b| b.is_ascii_hexdigit())
        })
        .unwrap();
    assert!(phone.screen().texts().contains(&sas));
    desktop.press("id:share-allow").unwrap();
    phone.press("id:chat-confirm").unwrap();
    phone.wait_for("id:chat-open-1").unwrap();
    desktop.wait_for("id:share-disconnect").unwrap();
    desktop.press("id:settings-open").unwrap();
    desktop
        .wait_for_gone("id:settings-nav-mobile", Duration::from_secs(2))
        .unwrap();
    phone.press("id:chat-open-1").unwrap();
    phone.wait_for("desktop question").unwrap();
    phone.wait_for("Received: desktop question").unwrap();
    // Follow-ups go to the same desktop session, with approvals resolved only on the Mac.
    phone
        .type_text("id:chat-input", "please write note.txt")
        .unwrap();
    phone.press("id:chat-send").unwrap();
    desktop.wait_for("Approval required").unwrap();
    phone.wait_for("Claude Code · Approve on desktop").unwrap();
    desktop.press("Deny").unwrap();
    phone.wait_for("Okay, cancelled the write.").unwrap();
    desktop.on_dialog(|_| DialogAnswer::Press("Enable Full access".into()));
    desktop.press("id:permission-select").unwrap();
    desktop.wait_for("Full access").unwrap();
    desktop.press("id:permission-option-full-access").unwrap();
    desktop.wait_for("Permissions: Full access ▾").unwrap();
    phone
        .wait_for_gone("id:chat-input", Duration::from_secs(3))
        .unwrap();
    phone.press("id:chat-back").unwrap();
    phone.wait_for("id:chat-new").unwrap();
    phone.press("id:chat-new").unwrap();
    phone.wait_for("id:chat-input").unwrap();
    phone.type_text("id:chat-input", "from the phone").unwrap();
    phone.press("id:chat-send").unwrap();
    phone.wait_for("Received: from the phone").unwrap();
    desktop.wait_for("id:session-more-2").unwrap();
    phone.press("id:chat-back").unwrap();
    phone.wait_for("id:chat-open-2").unwrap();
    phone.press("id:chat-open-2").unwrap();
    phone.wait_for("from the phone").unwrap();
    phone.wait_for("Received: from the phone").unwrap();
    desktop.press("id:share-disconnect").unwrap();
    phone.wait_for("id:chat-connect").unwrap();
    assert!(!phone.screen().texts().contains(&"from the phone"));
}

#[test]
fn settings_shows_detected_agents_and_disabling_hides_from_composer() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("settings");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // Open Settings: all three fake CLIs are detected locally.
    app.press("id:settings-open").unwrap();
    app.press("id:settings-nav-agents").unwrap();
    app.wait_for("Local Agents").unwrap();
    app.wait_for("Detected").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .all(|t| *t != "Done" && *t != "完成"),
        "settings changes apply immediately without a Done button: {:?}",
        app.screen().texts()
    );
    // Settings opens as its own window, so the main workspace stays on screen.
    assert!(
        app.screen().texts().iter().any(|t| *t == "New Session"),
        "main workspace should stay visible behind the settings window"
    );
    let texts = app.screen().texts();
    assert!(texts.iter().any(|t| *t == "Claude Code"), "{texts:?}");
    assert!(texts.iter().any(|t| *t == "Pi"), "{texts:?}");
    assert!(texts.iter().any(|t| *t == "Codex"), "{texts:?}");
    assert!(texts.iter().all(|t| *t != "Not detected"), "{texts:?}");
    app.wait_for("fake-claude 1.4.2 (Claude Code)").unwrap();
    app.wait_for("fake-pi 0.30.1").unwrap();
    app.wait_for("codex-cli 0.174.0").unwrap();
    app.wait_for("fake-qoder 2.1.0").unwrap();
    app.wait_for("codebuddy 3.4.5").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .any(|t| t.contains("Default Agent for New Sessions"))
    );

    // Disable Pi, close Settings, and confirm it cannot be selected in the composer.
    app.press("id:agent-toggle-pi").unwrap();
    app.wait_for("Disabled").unwrap();
    app.press("id:settings-open").unwrap();
    app.wait_for_gone("id:settings-nav-agents", std::time::Duration::from_secs(2))
        .unwrap();

    app.press("id:agent-select").unwrap();
    app.wait_for("Codex").unwrap();
    app.wait_for_gone("id:agent-option-pi", std::time::Duration::from_secs(2))
        .unwrap();
    app.press_key("escape").unwrap();

    // Re-enable Pi in Settings; it becomes selectable again.
    app.press("id:settings-open").unwrap();
    app.press("id:settings-nav-agents").unwrap();
    app.wait_for("Local Agents").unwrap();
    app.press("id:agent-toggle-pi").unwrap();
    app.press("id:settings-open").unwrap();
    app.wait_for_gone("id:settings-nav-agents", std::time::Duration::from_secs(2))
        .unwrap();
    app.press("id:agent-select").unwrap();
    app.press("id:agent-option-pi").unwrap();
    assert!(app.screen().texts().iter().any(|t| t.contains("Agent: Pi")));
}

#[test]
fn disabled_agent_persists_across_restarts() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = std::env::temp_dir().join(format!(
        "nsh-agent-ide-settings-data-{}",
        std::process::id()
    ));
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
        std::env::remove_var("NSH_AGENT_IDE_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
    }
    let start = || {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
        config.viewport = Size {
            width: px(1180.0),
            height: px(780.0),
        };
        config.data_dir = Some(data_dir.clone());
        Headless::start(config).expect("start headless app")
    };

    {
        let mut app = start();
        app.on_pick_paths(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        app.press("id:settings-open").unwrap();
        app.press("id:settings-nav-agents").unwrap();
        app.wait_for("Local Agents").unwrap();
        app.press("id:agent-toggle-pi").unwrap();
        app.wait_for("Disabled").unwrap();
    }
    let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
    assert!(state.contains("\"disabled_agents\""), "{state}");
    assert!(state.contains("\"pi\""), "{state}");

    {
        let mut app = start();
        app.wait_for("New Session").unwrap();
        app.press("id:agent-select").unwrap();
        app.wait_for("Codex").unwrap();
        app.wait_for_gone("id:agent-option-pi", std::time::Duration::from_secs(2))
            .unwrap();
    }
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn default_agent_for_new_sessions_can_be_set_and_persists() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir =
        std::env::temp_dir().join(format!("nsh-agent-ide-default-data-{}", std::process::id()));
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
        std::env::remove_var("NSH_AGENT_IDE_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
    }
    let start = || {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
        config.viewport = Size {
            width: px(1180.0),
            height: px(780.0),
        };
        config.data_dir = Some(data_dir.clone());
        Headless::start(config).expect("start headless app")
    };

    {
        let mut app = start();
        app.on_pick_paths(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();

        app.press("id:settings-open").unwrap();
        app.press("id:settings-nav-agents").unwrap();
        app.wait_for("Default Agent for New Sessions").unwrap();
        app.press("id:default-agent-select").unwrap();
        app.press("id:default-agent-pi").unwrap();
        app.press("id:settings-open").unwrap();
        app.wait_for_gone("id:settings-nav-agents", std::time::Duration::from_secs(2))
            .unwrap();

        // The existing session keeps its agent; only new sessions use the default.
        assert!(
            app.screen()
                .texts()
                .iter()
                .any(|t| t.contains("Agent: Claude Code"))
        );
        app.press("id:workspace-new-session-0").unwrap();
        app.wait_for("Agent: Pi ▾").unwrap();
    }
    let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
    assert!(state.contains("\"default_agent\": \"pi\""), "{state}");

    {
        let mut app = start();
        // A fresh session in the restored workspace starts on the saved default agent.
        app.wait_for("Agent: Pi ▾").unwrap();
    }
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn default_model_for_new_sessions_follows_agent_and_persists() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = std::env::temp_dir().join(format!(
        "nsh-agent-ide-default-model-data-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let pi_log = std::env::temp_dir().join(format!(
        "nsh-agent-ide-default-model-pi-{}.log",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&pi_log);
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::set_var("NSH_PI_BIN", fake_pi());
        std::env::set_var("NSH_CODEX_BIN", fake_codex());
        std::env::set_var("NSH_QODER_BIN", fake_qoder());
        std::env::set_var("NSH_CODEBUDDY_BIN", fake_codebuddy());
        std::env::remove_var("NSH_AGENT_IDE_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::set_var("NSH_FAKE_PI_LOG", &pi_log);
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
        std::env::remove_var("NSH_FAKE_ACP_LOG");
        std::env::remove_var("NSH_FAKE_TITLE_FAIL");
    }
    let start = || {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
        config.viewport = Size {
            width: px(1180.0),
            height: px(780.0),
        };
        config.data_dir = Some(data_dir.clone());
        Headless::start(config).expect("start headless app")
    };

    {
        let mut app = start();
        app.on_pick_paths(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();

        app.press("id:settings-open").unwrap();
        app.press("id:settings-nav-agents").unwrap();
        app.wait_for("Default Model for New Sessions").unwrap();
        app.press("id:default-model-select").unwrap();
        app.wait_for("Sonnet").unwrap();
        app.press("id:default-model-option-sonnet").unwrap();
        app.wait_for("Sonnet").unwrap();
        app.press("id:settings-open").unwrap();
        app.wait_for_gone("id:settings-nav-agents", std::time::Duration::from_secs(2))
            .unwrap();

        // Existing sessions keep their model; new sessions use the default.
        assert!(
            app.screen()
                .texts()
                .iter()
                .any(|t| t.contains("Model: Default")),
            "existing session should keep the provider default model: {:?}",
            app.screen().texts()
        );
        app.press("id:workspace-new-session-0").unwrap();
        app.wait_for("Model: Sonnet").unwrap();

        // The model options follow the selected default agent.
        app.press("id:settings-open").unwrap();
        app.press("id:settings-nav-agents").unwrap();
        app.wait_for("Default Model for New Sessions").unwrap();
        app.press("id:default-agent-select").unwrap();
        app.press("id:default-agent-pi").unwrap();
        app.press("id:default-model-select").unwrap();
        app.wait_for("Fake Pi Two").unwrap();
        assert!(
            app.screen().texts().iter().all(|t| *t != "Sonnet"),
            "Claude models should not appear for Pi: {:?}",
            app.screen().texts()
        );
        app.press("id:default-model-option-fake/fake-pi-two")
            .unwrap();
        app.wait_for("Fake Pi Two").unwrap();
        app.press("id:settings-open").unwrap();
        app.wait_for_gone("id:settings-nav-agents", std::time::Duration::from_secs(2))
            .unwrap();

        app.press("id:workspace-new-session-0").unwrap();
        app.wait_for("Agent: Pi ▾").unwrap();
        app.wait_for("Model: Fake Pi Two").unwrap();
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake pi.").unwrap();
        app.wait_for("Idle · $0.001").unwrap();
    }
    let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
    assert!(state.contains("\"default_models\""), "{state}");
    assert!(state.contains("\"default_agent\": \"pi\""), "{state}");
    assert!(state.contains("fake-pi-two"), "{state}");
    assert!(state.contains("sonnet"), "{state}");
    let logged = std::fs::read_to_string(&pi_log).unwrap_or_default();
    assert!(
        logged
            .lines()
            .any(|line| line.contains("\"control\": \"set_model\"")
                && line.contains("\"provider\": \"fake\"")
                && line.contains("\"modelId\": \"fake-pi-two\"")),
        "new Pi session should apply the default model: {logged}"
    );

    {
        let mut app = start();
        app.wait_for("Hello").unwrap();
        app.press("id:workspace-new-session-0").unwrap();
        app.wait_for("Agent: Pi ▾").unwrap();
        app.wait_for("Model: Fake Pi Two").unwrap();
    }
    let _ = std::fs::remove_dir_all(&data_dir);
    let _ = std::fs::remove_file(&pi_log);
}

#[test]
fn appearance_setting_switches_and_persists() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir =
        std::env::temp_dir().join(format!("nsh-agent-ide-appearance-{}", std::process::id()));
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
        std::env::remove_var("NSH_AGENT_IDE_NO_STATE");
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
    let mut app = Headless::start(config).expect("start headless app");
    app.on_pick_paths(vec![project]).unwrap();
    app.wait_for("Open Folder").unwrap();
    app.press("id:settings-open").unwrap();
    app.press("id:settings-nav-appearance").unwrap();
    app.wait_for("Theme").unwrap();
    assert!(
        app.screen().texts().iter().all(|t| *t != "Preview"),
        "appearance should not show a separate preview card: {:?}",
        app.screen().texts()
    );
    app.press("id:appearance-dark").unwrap();
    app.press("id:appearance-light").unwrap();
    app.press("id:appearance-dark").unwrap();
    app.press("id:settings-open").unwrap();
    app.wait_for_gone(
        "id:settings-nav-appearance",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
    assert!(state.contains("\"theme\": \"dark\""), "{state}");
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn language_switching_and_auto_persist() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir =
        std::env::temp_dir().join(format!("nsh-agent-ide-language-{}", std::process::id()));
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
        std::env::remove_var("NSH_AGENT_IDE_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
    }
    let start = || {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
        config.viewport = Size {
            width: px(1180.0),
            height: px(780.0),
        };
        config.data_dir = Some(data_dir.clone());
        Headless::start(config).expect("start headless app")
    };
    {
        let mut app = start();
        app.on_pick_paths(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("id:settings-open").unwrap();
        app.wait_for("Settings").unwrap();
        app.press("id:language-zh").unwrap();
        app.press("id:settings-nav-agents").unwrap();
        app.wait_for("新会话默认智能体").unwrap();
        assert!(app.screen().texts().iter().any(|t| *t == "设置"));
        app.press("id:settings-open").unwrap();
        app.wait_for_gone("id:settings-nav-agents", std::time::Duration::from_secs(2))
            .unwrap();
        app.wait_for("打开文件夹").unwrap();

        app.press("id:settings-open").unwrap();
        app.press("id:language-en").unwrap();
        app.press("id:settings-nav-agents").unwrap();
        app.wait_for("Default Agent for New Sessions").unwrap();
        app.press("id:settings-open").unwrap();
        app.wait_for_gone("id:settings-nav-agents", std::time::Duration::from_secs(2))
            .unwrap();
        app.wait_for("Open Folder").unwrap();

        app.press("id:settings-open").unwrap();
        app.press("id:language-zh").unwrap();
        app.press("id:settings-nav-agents").unwrap();
        app.wait_for("新会话默认智能体").unwrap();
    }
    let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
    assert!(state.contains("\"language\": \"zh\""), "{state}");

    {
        let mut app = start();
        app.wait_for("打开文件夹").unwrap();
        app.press("id:settings-open").unwrap();
        app.press("id:language-auto").unwrap();
        app.press("id:settings-nav-agents").unwrap();
        app.wait_for("Default Agent for New Sessions").unwrap();
    }
    let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
    assert!(state.contains("\"language\": \"auto\""), "{state}");
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn claude_effort_selection_launches_with_effort() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, log) = start_app("effort-claude");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.wait_for("Thinking: Default ▾").unwrap();
    app.press("id:effort-select").unwrap();
    app.wait_for("High").unwrap();
    app.press("id:effort-option-high").unwrap();
    app.wait_for("Thinking: High ▾").unwrap();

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
fn pi_thinking_level_switches_live() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("effort-pi");
    let log = pi_log("effort-pi-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.press("id:agent-select").unwrap();
    app.press("id:agent-option-pi").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake pi.").unwrap();
    app.wait_for("Thinking: Medium ▾").unwrap();

    app.press("id:effort-select").unwrap();
    app.wait_for("High").unwrap();
    app.press("id:effort-option-high").unwrap();
    app.wait_for("Thinking: High ▾").unwrap();

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("\"set_thinking_level\"") && logged.contains("\"high\""),
        "pi thinking level log: {logged}"
    );
}

#[test]
fn codex_effort_is_sent_with_turn_start() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("effort-codex");
    let log = codex_log("effort-codex-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.press("id:agent-select").unwrap();
    app.press("id:agent-option-codex").unwrap();
    app.press("id:model-select").unwrap();
    app.wait_for("Fake Codex Two").unwrap();
    app.press("model-option-fake-codex-two").unwrap();
    app.wait_for("Model: Fake Codex Two").unwrap();
    app.wait_for("Thinking: Default ▾").unwrap();
    app.press("id:effort-select").unwrap();
    app.wait_for("High").unwrap();
    app.press("id:effort-option-high").unwrap();
    app.wait_for("Thinking: High ▾").unwrap();

    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake codex.").unwrap();

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.lines().any(|line| line.contains("\"turn/start\"")
            && line.contains("\"effort\"")
            && line.contains("\"high\"")),
        "codex turn/start effort: {logged}"
    );
}

#[test]
fn qoder_effort_uses_set_config_option() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("effort-qoder");
    let log = acp_log("effort-qoder-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.press("id:agent-select").unwrap();
    app.press("id:agent-option-qoder").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake qoder.").unwrap();
    app.wait_for("Thinking: Medium ▾").unwrap();

    app.press("id:effort-select").unwrap();
    app.wait_for("High").unwrap();
    app.press("id:effort-option-high").unwrap();
    app.wait_for("Thinking: High ▾").unwrap();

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
    app.press("id:agent-select").unwrap();
    app.press("id:agent-option-qoder").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake qoder.").unwrap();
    app.wait_for("Thinking: Medium ▾").unwrap();
    app.press("id:effort-select").unwrap();
    app.wait_for("High").unwrap();
    app.press("id:effort-option-high").unwrap();
    app.wait_for("Thinking: High ▾").unwrap();

    // Switching to a non-reasoning model removes reasoning_effort from configOptions:
    // Thinking disappears and no invalid config write is sent.
    let before_non_reasoning = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.press("id:model-select").unwrap();
    app.wait_for("Fake Qoder One").unwrap();
    app.press("model-option-fake-qoder-one").unwrap();
    app.wait_for("Model: Fake Qoder One · 0.30x").unwrap();
    app.wait_for_gone("id:effort-select", std::time::Duration::from_secs(2))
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
    app.press("id:model-select").unwrap();
    app.wait_for("Fake Qoder Two").unwrap();
    app.press("model-option-fake-qoder-two").unwrap();
    app.wait_for("Model: Fake Qoder Two · 1.50x").unwrap();
    app.wait_for("Thinking: High ▾").unwrap();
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
fn workspace_builtin_icon_persists_across_restarts() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = std::env::temp_dir().join(format!(
        "nsh-agent-ide-workspace-icon-{}",
        std::process::id()
    ));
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
        std::env::remove_var("NSH_AGENT_IDE_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
    }
    let start = || {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
        config.viewport = Size {
            width: px(1180.0),
            height: px(780.0),
        };
        config.data_dir = Some(data_dir.clone());
        Headless::start(config).expect("start headless app")
    };
    {
        let mut app = start();
        app.on_pick_paths(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        app.press("id:workspace-more-0").unwrap();
        app.wait_for("Workspace settings").unwrap();
        app.press("Workspace settings").unwrap();
        app.wait_for("Workspace icon").unwrap();
        app.press("id:workspace-icon-option-rocket").unwrap();
        app.press("id:workspace-settings-close").unwrap();
        app.wait_for_gone(
            "id:workspace-icon-upload",
            std::time::Duration::from_secs(2),
        )
        .unwrap();
    }
    let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
    assert!(state.contains("\"icon\": \"builtin:rocket\""), "{state}");

    {
        let mut app = start();
        app.wait_for("New Session").unwrap();
        app.press("id:workspace-more-0").unwrap();
        app.wait_for("Workspace settings").unwrap();
        app.press("Workspace settings").unwrap();
        app.wait_for("Workspace icon").unwrap();
        // A saved icon makes the picker offer Clear.
        app.wait_for("Clear").unwrap();
    }
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn workspace_icon_uploads_a_local_image() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = std::env::temp_dir().join(format!(
        "nsh-agent-ide-workspace-icon-upload-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let image = data_dir.join("icon.png");
    std::fs::write(
        &image,
        [
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, b'I', b'H',
            b'D', b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, b'I', b'D', b'A', b'T', 0x78,
            0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00,
            0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
        ],
    )
    .unwrap();
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::set_var("NSH_PI_BIN", fake_pi());
        std::env::set_var("NSH_CODEX_BIN", fake_codex());
        std::env::set_var("NSH_QODER_BIN", fake_qoder());
        std::env::set_var("NSH_CODEBUDDY_BIN", fake_codebuddy());
        std::env::remove_var("NSH_AGENT_IDE_NO_STATE");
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
    let mut app = Headless::start(config).expect("start headless app");
    app.on_pick_paths(vec![project]).unwrap();
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.press("id:workspace-more-0").unwrap();
    app.wait_for("Workspace settings").unwrap();
    app.press("Workspace settings").unwrap();
    app.wait_for("Workspace icon").unwrap();
    app.on_pick_paths(vec![image]).unwrap();
    app.press("id:workspace-icon-upload").unwrap();
    app.wait_for("Clear").unwrap();
    app.press("id:workspace-settings-close").unwrap();
    app.wait_for_gone(
        "id:workspace-icon-upload",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    let copied = data_dir.join("workspace-icons/workspace-1.png");
    assert!(copied.is_file(), "uploaded icon copied: {copied:?}");
    let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
    assert!(
        state.contains("workspace-icons/workspace-1.png"),
        "icon path saved: {state}"
    );
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn restored_history_loads_in_background() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir =
        std::env::temp_dir().join(format!("nsh-agent-ide-history-data-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let codex_home = data_dir.join("codex-home");
    let rollout_dir = codex_home.join("sessions/2026/01/01");
    std::fs::create_dir_all(&rollout_dir).unwrap();
    let session_id = "33333333-4444-4555-8666-777777777777";
    let cwd = project.to_string_lossy().to_string();
    let rollout = [
        format!(
            r#"{{"type":"session_meta","payload":{{"id":"{session_id}","cwd":{}}}}}"#,
            serde_json::to_string(&cwd).unwrap()
        ),
        r#"{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"old question"}]}}"#.to_owned(),
        r#"{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"old answer"}]}}"#.to_owned(),
    ]
    .join("\n");
    std::fs::write(
        rollout_dir.join(format!("rollout-2026-01-01T00-00-00-{session_id}.jsonl")),
        rollout,
    )
    .unwrap();
    let state = serde_json::json!({
        "workspaces": [{
            "path": project.to_string_lossy(),
            "sessions": [{"provider": "codex", "id": session_id}],
        }],
        "active_workspace": 0,
    });
    std::fs::write(
        data_dir.join("state.json"),
        serde_json::to_string_pretty(&state).unwrap(),
    )
    .unwrap();
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::set_var("NSH_PI_BIN", fake_pi());
        std::env::set_var("NSH_CODEX_BIN", fake_codex());
        std::env::set_var("NSH_QODER_BIN", fake_qoder());
        std::env::set_var("NSH_CODEBUDDY_BIN", fake_codebuddy());
        std::env::remove_var("NSH_AGENT_IDE_NO_STATE");
        std::env::set_var("CODEX_HOME", &codex_home);
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
    }
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
    config.viewport = Size {
        width: px(1180.0),
        height: px(780.0),
    };
    config.data_dir = Some(data_dir.clone());
    let mut app = Headless::start(config).expect("start headless app");
    app.wait_for("Old question").unwrap();
    app.wait_for("old answer").unwrap();
    assert!(
        app.screen().texts().iter().any(|t| *t == "old question"),
        "restored user message: {:?}",
        app.screen().texts()
    );
    unsafe {
        std::env::remove_var("CODEX_HOME");
    }
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn switching_sessions_opens_transcript_at_latest_without_animated_scroll() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = std::env::temp_dir().join(format!(
        "nsh-agent-ide-switch-scroll-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let codex_home = data_dir.join("codex-home");
    let rollout_dir = codex_home.join("sessions/2026/01/01");
    std::fs::create_dir_all(&rollout_dir).unwrap();
    let cwd = project.to_string_lossy().to_string();
    let sessions = [
        ("11111111-2222-4333-8444-555555555551", "alpha", "Alpha"),
        ("11111111-2222-4333-8444-555555555552", "beta", "Beta"),
    ];
    for (id, prefix, _title) in sessions {
        let mut lines = vec![format!(
            r#"{{"type":"session_meta","payload":{{"id":"{id}","cwd":{}}}}}"#,
            serde_json::to_string(&cwd).unwrap()
        )];
        for i in 0..40 {
            lines.push(format!(
                r#"{{"type":"response_item","payload":{{"type":"message","role":"user","content":[{{"type":"input_text","text":"{prefix} question {i}"}}]}}}}"#
            ));
            lines.push(format!(
                r#"{{"type":"response_item","payload":{{"type":"message","role":"assistant","content":[{{"type":"output_text","text":"{prefix} answer {i}"}}]}}}}"#
            ));
        }
        std::fs::write(
            rollout_dir.join(format!("rollout-2026-01-01T00-00-00-{id}.jsonl")),
            lines.join("\n"),
        )
        .unwrap();
    }
    let state = serde_json::json!({
        "workspaces": [{
            "path": project.to_string_lossy(),
            "sessions": [
                {"provider": "codex", "id": sessions[0].0, "title": sessions[0].2},
                {"provider": "codex", "id": sessions[1].0, "title": sessions[1].2},
            ],
        }],
        "active_workspace": 0,
    });
    std::fs::write(
        data_dir.join("state.json"),
        serde_json::to_string_pretty(&state).unwrap(),
    )
    .unwrap();
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::set_var("NSH_PI_BIN", fake_pi());
        std::env::set_var("NSH_CODEX_BIN", fake_codex());
        std::env::set_var("NSH_QODER_BIN", fake_qoder());
        std::env::set_var("NSH_CODEBUDDY_BIN", fake_codebuddy());
        std::env::remove_var("NSH_AGENT_IDE_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
        std::env::remove_var("NSH_FAKE_ACP_LOG");
        std::env::set_var("CODEX_HOME", &codex_home);
    }
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
    config.viewport = Size {
        width: px(1180.0),
        height: px(780.0),
    };
    config.data_dir = Some(data_dir.clone());
    let mut app = Headless::start(config).expect("start headless app");
    let animated_scroll = |app: &Headless| {
        app.screen().commands().iter().any(|(_, command)| {
            matches!(
                command,
                nsh_core::Command::ScrollTo {
                    animated: true,
                    ..
                }
            )
        })
    };

    app.wait_for("alpha answer 39").unwrap();
    app.clear_commands();
    app.press("Beta").unwrap();
    app.wait_for("beta answer 39").unwrap();
    app.wait(std::time::Duration::from_millis(100)).unwrap();
    assert!(
        !animated_scroll(&app),
        "switching to another session animated its scroll: {:?}",
        app.screen().commands()
    );

    app.clear_commands();
    app.press("Alpha").unwrap();
    app.wait_for("alpha answer 39").unwrap();
    app.wait(std::time::Duration::from_millis(100)).unwrap();
    assert!(
        !animated_scroll(&app),
        "switching back animated the scroll: {:?}",
        app.screen().commands()
    );

    unsafe {
        std::env::remove_var("CODEX_HOME");
    }
    let _ = std::fs::remove_dir_all(&data_dir);
}

// --- Qoder provider (ACP) ---------------------------------------------------

const QODER_SESSION_ID: &str = "77777777-1111-4222-8333-444444444444";

fn acp_log(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("nsh-agent-ide-{tag}-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&path);
    unsafe {
        std::env::set_var("NSH_FAKE_ACP_LOG", &path);
    }
    path
}

#[test]
fn qoder_provider_chats_switches_models_approves_tools_and_stops() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("qoder");
    let log = acp_log("qoder-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    app.press("id:agent-select").unwrap();
    app.press("id:agent-option-qoder").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .any(|t| t.contains("Agent: Qoder"))
    );

    // Models come from ACP session/new; switching before the first message is
    // applied with session/set_model once the session id exists.
    app.press("id:model-select").unwrap();
    app.wait_for("Fake Qoder Two").unwrap();
    app.wait_for("id:model-multiplier-fake-qoder-two").unwrap();
    app.wait_for("1.50x").unwrap();
    app.press("model-option-fake-qoder-two").unwrap();
    app.wait_for("Model: Fake Qoder Two · 1.50x").unwrap();

    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake qoder.").unwrap();
    app.wait_for("Idle").unwrap();
    app.wait_for_gone("id:agent-select", std::time::Duration::from_secs(2))
        .unwrap();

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

    // Full access auto-answers ACP permission requests without the approval bar.
    app.on_dialog(|_| DialogAnswer::Press("Enable Full access".into()));
    app.press("id:permission-select").unwrap();
    app.wait_for("Full access").unwrap();
    app.press("id:permission-option-full-access").unwrap();
    app.wait_for("Permissions: Full access ▾").unwrap();
    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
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
        after[before..].contains("\"permission_option\": \"proceed_always\""),
        "full access auto allow log: {after}"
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
fn qoder_session_resumes_with_acp_session_load() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir =
        std::env::temp_dir().join(format!("nsh-agent-ide-qoder-data-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log1 =
        std::env::temp_dir().join(format!("nsh-agent-ide-qoder-r1-{}.log", std::process::id()));
    let log2 =
        std::env::temp_dir().join(format!("nsh-agent-ide-qoder-r2-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log1);
    let _ = std::fs::remove_file(&log2);
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::set_var("NSH_PI_BIN", fake_pi());
        std::env::set_var("NSH_CODEX_BIN", fake_codex());
        std::env::set_var("NSH_QODER_BIN", fake_qoder());
        std::env::set_var("NSH_CODEBUDDY_BIN", fake_codebuddy());
        std::env::remove_var("NSH_AGENT_IDE_NO_STATE");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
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
        Headless::start(config).expect("start headless app")
    };

    {
        let mut app = start(&log1);
        app.on_pick_paths(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        app.press("id:agent-select").unwrap();
        app.press("id:agent-option-qoder").unwrap();
        app.press("id:model-select").unwrap();
        app.wait_for("Fake Qoder Two").unwrap();
        app.press("model-option-fake-qoder-two").unwrap();
        app.wait_for("Model: Fake Qoder Two · 1.50x").unwrap();
        app.wait_for("Thinking: Medium ▾").unwrap();
        app.press("id:effort-select").unwrap();
        app.wait_for("High").unwrap();
        app.press("id:effort-option-high").unwrap();
        app.wait_for("Thinking: High ▾").unwrap();
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake qoder.").unwrap();
        app.wait_for("Idle").unwrap();
    }
    let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
    assert!(state.contains(QODER_SESSION_ID), "{state}");
    assert!(state.contains("\"provider\": \"qoder\""), "{state}");
    assert!(state.contains("\"title\": \"Hello\""), "{state}");
    assert!(state.contains("\"title_source\": \"auto\""), "{state}");
    assert!(state.contains("\"effort\": \"high\""), "{state}");
    assert!(state.contains("\"name\": \"Fake Qoder Two\""), "{state}");

    {
        let mut app = start(&log2);
        app.wait_for("Hello").unwrap();
        app.wait_for("Model: Fake Qoder Two · 1.50x").unwrap();
        app.wait_for("Thinking: High ▾").unwrap();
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
    let _ = std::fs::remove_dir_all(&data_dir);
}

// --- CodeBuddy provider (ACP) ----------------------------------------------

const CODEBUDDY_SESSION_ID: &str = "77777777-1111-4222-8333-444444444444";

#[test]
fn codebuddy_provider_chats_switches_models_approves_legacy_tools_and_stops() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("codebuddy");
    let log = acp_log("codebuddy-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    app.press("id:agent-select").unwrap();
    app.press("id:agent-option-codebuddy").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .any(|t| t.contains("Agent: CodeBuddy"))
    );
    app.wait_for("Permissions: Ask for approval ▾").unwrap();

    // Model catalog from ACP session/new (and out-of-order config_option_update).
    app.press("id:model-select").unwrap();
    app.wait_for("Fake CB Two").unwrap();
    app.wait_for("id:model-multiplier-fake-cb-two").unwrap();
    app.wait_for("1.20x").unwrap();
    app.press("model-option-fake-cb-two").unwrap();
    app.wait_for("Model: Fake CB Two · 1.20x").unwrap();

    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake codebuddy.").unwrap();
    app.wait_for("Idle").unwrap();
    app.wait_for_gone("id:agent-select", std::time::Duration::from_secs(2))
        .unwrap();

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
    app.press("id:agent-select").unwrap();
    app.press("id:agent-option-codebuddy").unwrap();
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Approval required").unwrap();
    app.press("Deny").unwrap();
    app.wait_for("Okay, cancelled the write.").unwrap();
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
fn codebuddy_session_resumes_with_acp_session_load() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = std::env::temp_dir().join(format!(
        "nsh-agent-ide-codebuddy-data-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log1 = std::env::temp_dir().join(format!(
        "nsh-agent-ide-codebuddy-r1-{}.log",
        std::process::id()
    ));
    let log2 = std::env::temp_dir().join(format!(
        "nsh-agent-ide-codebuddy-r2-{}.log",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&log1);
    let _ = std::fs::remove_file(&log2);
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::set_var("NSH_PI_BIN", fake_pi());
        std::env::set_var("NSH_CODEX_BIN", fake_codex());
        std::env::set_var("NSH_QODER_BIN", fake_qoder());
        std::env::set_var("NSH_CODEBUDDY_BIN", fake_codebuddy());
        std::env::remove_var("NSH_AGENT_IDE_NO_STATE");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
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
        Headless::start(config).expect("start headless app")
    };

    {
        let mut app = start(&log1);
        app.on_pick_paths(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        app.press("id:agent-select").unwrap();
        app.press("id:agent-option-codebuddy").unwrap();
        app.press("id:model-select").unwrap();
        app.wait_for("Fake CB Two").unwrap();
        app.press("model-option-fake-cb-two").unwrap();
        app.wait_for("Model: Fake CB Two · 1.20x").unwrap();
        app.wait_for("Thinking: Medium ▾").unwrap();
        app.press("id:effort-select").unwrap();
        app.wait_for("High").unwrap();
        app.press("id:effort-option-high").unwrap();
        app.wait_for("Thinking: High ▾").unwrap();
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake codebuddy.").unwrap();
        app.wait_for("Idle").unwrap();
    }
    let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
    assert!(state.contains(CODEBUDDY_SESSION_ID), "{state}");
    assert!(state.contains("\"provider\": \"codebuddy\""), "{state}");
    assert!(state.contains("\"title\": \"Hello\""), "{state}");
    assert!(state.contains("\"title_source\": \"auto\""), "{state}");
    assert!(state.contains("\"effort\": \"high\""), "{state}");
    assert!(state.contains("\"name\": \"Fake CB Two\""), "{state}");

    {
        let mut app = start(&log2);
        app.wait_for("Hello").unwrap();
        app.wait_for("Model: Fake CB Two · 1.20x").unwrap();
        app.wait_for("Thinking: High ▾").unwrap();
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
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn composer_shows_git_branch_and_context_usage() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project, _log) = start_app("status-strip");

    // Create the repo metadata after opening; the branch is refreshed when
    // the next turn finishes (and whenever the window regains focus).
    std::fs::create_dir_all(project.join(".git")).unwrap();
    std::fs::write(project.join(".git/HEAD"), "ref: refs/heads/feat/composer\n").unwrap();

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();

    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for("feat/composer").unwrap();
    // fake-claude reports 12,500 context tokens of a 200,000 window -> 6%.
    app.wait_for("6%").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts.iter().any(|t| *t == "feat/composer"),
        "branch chip: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| *t == "6%"),
        "context percent: {texts:?}"
    );
}

#[test]
fn assistant_markdown_code_blocks_render_with_header() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("code-block");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.type_text(input_selector(), "codeblock").unwrap();
    app.submit(input_selector()).unwrap();

    app.wait_for("Here is the code:").unwrap();
    app.wait_for("Idle · $0.001").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts.iter().any(|t| *t == "rust"),
        "code block language label: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.contains("main") || t.contains("println")),
        "highlighted code content: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| *t == "Copy"),
        "code block copy button: {texts:?}"
    );
}

#[test]
fn token_speed_is_shown_for_completed_turns() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("token-speed");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();

    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for("Idle · $0.001").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts.iter().any(|t| t.contains("tok/s")),
        "token speed chip or turn footer: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("500 out")),
        "turn output token count: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| *t == "2000 tok/s"),
        "speed chip: {texts:?}"
    );
}

#[test]
fn composer_local_slash_commands_and_model_menu() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("slash-local");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // `/help` executes locally without starting a turn.
    app.type_text(input_selector(), "/help").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for(
        "Available commands:\n/help — Show available commands\n/context — Show current context usage\n/clear — Start a fresh session\n/model — Choose the model\nType @ to mention a workspace file.",
    )
    .unwrap();

    // `/context` answers locally.
    app.type_text(input_selector(), "/context").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("No context data yet — send a message first.")
        .unwrap();

    // `/model` opens the model menu instead of sending.
    app.type_text(input_selector(), "/model").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Default (recommended)").unwrap();
}

#[test]
fn sidebar_width_can_be_dragged_clamped_and_persists() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = std::env::temp_dir().join(format!(
        "nsh-agent-ide-sidebar-width-{}",
        std::process::id()
    ));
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
        std::env::remove_var("NSH_AGENT_IDE_NO_STATE");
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
            (width(&app) - 296.0).abs() < 1.0,
            "initial width {}",
            width(&app)
        );

        app.drag(
            "id:sidebar-resize-handle",
            point(px(80.0), px(0.0)),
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
    let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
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
fn composer_has_compact_top_padding_icon_send_and_right_aligned_selectors() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("composer-layout");
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.wait_for("id:composer-send").unwrap();

    let bounds = |app: &Headless, selector: &str| {
        app.screen()
            .layout(selector)
            .unwrap_or_else(|error| panic!("layout {selector}: {error}"))
            .unwrap_or_else(|| panic!("{selector} is laid out"))
            .bounds
    };
    let card = bounds(&app, "id:composer-card");
    let input = bounds(&app, "id:composer-input");
    let attach = bounds(&app, "id:composer-attach");
    let agent = bounds(&app, "id:agent-select");
    let model = bounds(&app, "id:model-select");
    let effort = bounds(&app, "id:effort-select");
    let send = bounds(&app, "id:composer-send");

    let top_gap = input.origin.y.0 - card.origin.y.0;
    assert!(
        (4.0..=12.0).contains(&top_gap),
        "composer input should sit close to the card top: gap {top_gap}"
    );

    // Agent/model/effort are right-aligned in order, immediately left of Send.
    let right = |b: &Bounds<Points>| b.origin.x.0 + b.size.width.0;
    assert!(attach.origin.x.0 < agent.origin.x.0, "{attach:?} {agent:?}");
    assert!(right(&agent) <= model.origin.x.0, "{agent:?} {model:?}");
    assert!(right(&model) <= effort.origin.x.0, "{model:?} {effort:?}");
    assert!(right(&effort) <= send.origin.x.0, "{effort:?} {send:?}");
    assert!(
        send.origin.x.0 - right(&effort) <= 10.0,
        "selectors should hug the send button: {effort:?} {send:?}"
    );
    assert!(
        (right(&send) - (card.origin.x.0 + card.size.width.0 - 15.0)).abs() <= 2.0,
        "send button should sit at the card's right edge: {card:?} {send:?}"
    );
    assert!(
        (send.size.width.0 - 34.0).abs() <= 1.0 && (send.size.height.0 - 34.0).abs() <= 1.0,
        "send button should be a compact icon button: {send:?}"
    );

    // The send button is icon-only while keeping its accessible name.
    assert!(
        app.screen().texts().iter().all(|text| *text != "Send"),
        "send button should not render text: {:?}",
        app.screen().texts()
    );
    let send_node = app
        .screen()
        .accessibility(Some("id:composer-send"))
        .unwrap()
        .expect("send button in accessibility tree");
    assert_eq!(send_node.name, "Send");
}

#[test]
fn composer_mention_menu_inserts_workspace_path() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project, log) = start_app("mention");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(project.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(project.join("README.md"), "# Demo\n").unwrap();

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    app.type_text(input_selector(), "look at @main").unwrap();
    app.wait_for("trigger-option-0").ok();
    // The custom menu rows render as pressable views; select the first match.
    app.press("id:trigger-option-0").unwrap();
    app.wait_for("look at @src/main.rs").ok();
    app.submit(input_selector()).unwrap();
    app.wait_for("Received: look at @src/main.rs").unwrap();

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("@src/main.rs"),
        "prompt should include mentioned path: {logged}"
    );
}

#[test]
fn composer_attachments_send_paths_and_images() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project, log) = start_app("attach");
    let notes = project.join("notes.txt");
    let image = project.join("shot.png");
    std::fs::write(&notes, "remember the milk\n").unwrap();
    // 1x1 transparent PNG.
    std::fs::write(
        &image,
        [
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, b'I', b'H',
            b'D', b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, b'I', b'D', b'A', b'T', 0x78,
            0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00,
            0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
        ],
    )
    .unwrap();

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    app.on_pick_paths(vec![notes.clone(), image.clone()])
        .unwrap();
    app.press("id:composer-attach").unwrap();
    app.wait_for("notes.txt").unwrap();
    app.wait_for("shot.png").unwrap();

    app.type_text(input_selector(), "check these").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Received: check these").unwrap();

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("@notes.txt"),
        "file path attached: {logged}"
    );
    assert!(
        logged.contains("\"type\": \"image\"") && logged.contains("\"media_type\": \"image/png\""),
        "image content block sent: {logged}"
    );
}

#[test]
fn images_open_in_full_window_viewer() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project, _log) = start_app("image-viewer");
    let image = project.join("shot.png");
    // 1x1 transparent PNG.
    std::fs::write(
        &image,
        [
            0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, b'I', b'H',
            b'D', b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, b'I', b'D', b'A', b'T', 0x78,
            0x9c, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00,
            0x00, 0x00, 0x00, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
        ],
    )
    .unwrap();

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // A composer thumbnail opens the full-window viewer before sending.
    app.on_pick_paths(vec![image]).unwrap();
    app.press("id:composer-attach").unwrap();
    app.wait_for("label:Preview image shot.png").unwrap();
    app.press("label:Preview image shot.png").unwrap();
    app.wait_for("id:image-viewer").unwrap();
    // Escape dismisses the viewer.
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:image-viewer", std::time::Duration::from_secs(5))
        .unwrap();

    // The sent user bubble keeps a clickable thumbnail.
    app.type_text(input_selector(), "please show a screenshot")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Here is the screenshot.").unwrap();
    app.wait_for("label:View image shot.png").unwrap();
    app.press("label:View image shot.png").unwrap();
    app.wait_for("id:image-viewer").unwrap();
    app.wait_for("100%").unwrap();
    app.press("id:image-viewer-zoom-in").unwrap();
    app.wait_for("120%").unwrap();
    app.press("id:image-viewer-zoom-reset").unwrap();
    app.wait_for("100%").unwrap();
    // A press on the backdrop (outside the image) closes it too.
    app.press_at("id:image-viewer-backdrop", point(px(12.0), px(12.0)))
        .unwrap();
    app.wait_for_gone("id:image-viewer", std::time::Duration::from_secs(5))
        .unwrap();

    // Tool-returned images render in the tool card and share the viewer.
    app.wait_for("label:View tool image").unwrap();
    app.press("label:View tool image").unwrap();
    app.wait_for("id:image-viewer").unwrap();
    app.press("id:image-viewer-close").unwrap();
    app.wait_for_gone("id:image-viewer", std::time::Duration::from_secs(5))
        .unwrap();

    // A workspace-relative Markdown image resolves against the session cwd
    // and opens in the same viewer when pressed.
    app.type_text(input_selector(), "please draw a diagram")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Here is the diagram:").unwrap();
    app.wait_for("id:markdown-image").unwrap();
    app.press("id:markdown-image").unwrap();
    app.wait_for("id:image-viewer").unwrap();
    app.press("id:image-viewer-close").unwrap();
    app.wait_for_gone("id:image-viewer", std::time::Duration::from_secs(5))
        .unwrap();
}

#[test]
fn composer_provider_slash_commands_come_from_claude_init() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("slash-provider");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // First turn starts the process; init advertises the `review` command.
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for("Idle · $0.001").unwrap();

    app.type_text(input_selector(), "/rev").unwrap();
    app.wait_for("trigger-option-0").ok();
    app.press("id:trigger-option-0").unwrap();
    app.wait_for("/review").ok();
    app.submit(input_selector()).unwrap();
    app.wait_for("Received: /review").unwrap();
}

#[test]
fn workspace_more_menu_renames_and_collapses() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = std::env::temp_dir().join(format!(
        "nsh-agent-ide-workspace-menu-{}",
        std::process::id()
    ));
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
        std::env::remove_var("NSH_AGENT_IDE_NO_STATE");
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
    let mut app = Headless::start(config).expect("start headless app");
    app.on_pick_paths(vec![project]).unwrap();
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
    let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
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
    let data_dir = std::env::temp_dir().join(format!(
        "nsh-agent-ide-sidebar-search-{}",
        std::process::id()
    ));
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
        std::env::remove_var("NSH_AGENT_IDE_NO_STATE");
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
    let mut app = Headless::start(config).expect("start headless app");
    app.on_pick_paths(vec![project]).unwrap();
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

    // Session row More menu offers copy-ID (when saved) and delete.
    app.press("Session actions for New Session").unwrap();
    app.wait_for("Delete session").unwrap();
    app.press("Delete session").unwrap();
    app.wait_for("Session actions for New Session").unwrap();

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
    app.right_click("Session actions for New Session").unwrap();
    app.wait_for("Rename session").unwrap();
    app.wait_for("Delete session").unwrap();
    app.press("Rename session").unwrap();
    app.wait_for("id:session-rename-input-1").unwrap();
    app.clear("id:session-rename-input-1").unwrap();
    app.type_text("id:session-rename-input-1", "Context Chat")
        .unwrap();
    app.press("id:session-rename-save-1").unwrap();
    app.wait_for("Context Chat").unwrap();

    // The workspace context menu can start a new session directly.
    app.right_click("id:workspace-toggle-0").unwrap();
    app.wait_for("New session").unwrap();
    app.press("id:workspace-menu-new-session-0").unwrap();
    app.wait_for("id:session-more-2").unwrap();
}

#[test]
fn manual_regenerate_title_uses_provider_and_persists() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir =
        std::env::temp_dir().join(format!("nsh-agent-ide-title-regen-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log = std::env::temp_dir().join(format!(
        "nsh-agent-ide-title-regen-{}.log",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&log);
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::set_var("NSH_PI_BIN", fake_pi());
        std::env::set_var("NSH_CODEX_BIN", fake_codex());
        std::env::set_var("NSH_QODER_BIN", fake_qoder());
        std::env::set_var("NSH_CODEBUDDY_BIN", fake_codebuddy());
        std::env::remove_var("NSH_AGENT_IDE_NO_STATE");
        std::env::remove_var("NSH_FAKE_TITLE_FAIL");
        std::env::set_var("NSH_FAKE_CLAUDE_LOG", &log);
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
        Headless::start(config).expect("start headless app")
    };
    {
        let mut app = start();
        app.on_pick_paths(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake claude.").unwrap();
        app.wait_for("Idle · $0.001").unwrap();

        app.press("id:session-more-1").unwrap();
        app.wait_for("Regenerate title").unwrap();
        app.press("id:session-menu-regenerate-1").unwrap();
        app.wait_for("Refined fake claude title").unwrap();
        let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
        assert!(
            state.contains("\"title\": \"Refined fake claude title\""),
            "regenerated title saved: {state}"
        );
        assert!(state.contains("\"title_source\": \"auto\""), "{state}");
        assert!(state.contains("\"title_stage\": \"refined\""), "{state}");

        let logged = std::fs::read_to_string(&log).unwrap_or_default();
        let title_line = logged
            .lines()
            .find(|line| line.contains("--no-session-persistence"))
            .expect("title invocation logged");
        for flag in [
            "--print",
            "--output-format",
            "--system-prompt",
            "--no-session-persistence",
            "--tools",
            "<recent_conversation>",
        ] {
            assert!(title_line.contains(flag), "missing {flag}: {title_line}");
        }
        assert!(
            title_line.contains("\"--\""),
            "prompt must be separated from variadic --tools: {title_line}"
        );
    }
    {
        let mut app = start();
        app.wait_for("Refined fake claude title").unwrap();
    }
    let _ = std::fs::remove_dir_all(&data_dir);
    let _ = std::fs::remove_file(&log);
}

#[test]
fn manual_regenerate_title_works_for_every_provider() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let cases = [
        (
            "pi",
            "Hello, I'm fake pi.",
            "Idle · $0.001",
            "Refined fake pi title",
        ),
        (
            "codex",
            "Hello, I'm fake codex.",
            "Idle",
            "Refined fake codex title",
        ),
        (
            "qoder",
            "Hello, I'm fake qoder.",
            "Idle",
            "Refined fake qoder title",
        ),
        (
            "codebuddy",
            "Hello, I'm fake codebuddy.",
            "Idle",
            "Refined fake codebuddy title",
        ),
    ];
    for (tag, greeting, idle, refined) in cases {
        let (mut app, _project, _log) = start_app(&format!("title-{tag}"));
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        app.press("id:agent-select").unwrap();
        app.press(&format!("id:agent-option-{tag}")).unwrap();
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for(greeting).unwrap();
        app.wait_for(idle).unwrap();

        app.press("id:session-more-1").unwrap();
        app.wait_for("Regenerate title").unwrap();
        app.press("id:session-menu-regenerate-1").unwrap();
        app.wait_for(refined).unwrap();
    }
}

#[test]
fn auto_title_refinement_is_off_by_default_and_can_be_enabled() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir =
        std::env::temp_dir().join(format!("nsh-agent-ide-title-auto-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log = std::env::temp_dir().join(format!(
        "nsh-agent-ide-title-auto-{}.log",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&log);
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::set_var("NSH_PI_BIN", fake_pi());
        std::env::set_var("NSH_CODEX_BIN", fake_codex());
        std::env::set_var("NSH_QODER_BIN", fake_qoder());
        std::env::set_var("NSH_CODEBUDDY_BIN", fake_codebuddy());
        std::env::remove_var("NSH_AGENT_IDE_NO_STATE");
        std::env::remove_var("NSH_FAKE_TITLE_FAIL");
        std::env::set_var("NSH_FAKE_CLAUDE_LOG", &log);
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
        Headless::start(config).expect("start headless app")
    };
    let title_calls = || {
        std::fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .filter(|line| line.contains("--no-session-persistence"))
            .count()
    };
    {
        let mut app = start();
        app.on_pick_paths(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake claude.").unwrap();
        app.wait_for("Idle · $0.001").unwrap();

        let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
        assert!(state.contains("\"title\": \"Hello\""), "{state}");
        assert!(state.contains("\"title_stage\": \"seed\""), "{state}");
        assert!(state.contains("\"auto_title_summary\": false"), "{state}");
        assert_eq!(
            title_calls(),
            0,
            "automatic refinement must stay off by default"
        );

        app.press("id:settings-open").unwrap();
        app.wait_for("Refine session titles with AI").unwrap();
        app.press("id:setting-auto-title-summary").unwrap();
        let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
        assert!(state.contains("\"auto_title_summary\": true"), "{state}");
        app.press("id:settings-open").unwrap();
        app.wait_for_gone("id:settings-nav-general", std::time::Duration::from_secs(2))
            .unwrap();
    }
    {
        let mut app = start();
        app.wait_for("Hello").unwrap();
        app.type_text(input_selector(), "hello again").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake claude.").unwrap();
        app.wait_for("Idle · $0.001").unwrap();
        app.wait_for("Refined fake claude title").unwrap();
        let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
        assert!(
            state.contains("\"title\": \"Refined fake claude title\""),
            "{state}"
        );
        assert!(state.contains("\"title_source\": \"auto\""), "{state}");
        assert!(state.contains("\"title_stage\": \"refined\""), "{state}");
        assert_eq!(title_calls(), 1);

        // Once refined, later turns do not call the model again.
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake claude.").unwrap();
        app.wait_for("Idle · $0.001").unwrap();
        assert_eq!(title_calls(), 1);
    }
    let _ = std::fs::remove_dir_all(&data_dir);
    let _ = std::fs::remove_file(&log);
}

#[test]
fn manual_regenerate_title_failure_keeps_title() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("title-fail");
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for("Idle · $0.001").unwrap();
    app.wait_for("Hello").unwrap();

    unsafe {
        std::env::set_var("NSH_FAKE_TITLE_FAIL", "1");
    }
    app.press("id:session-more-1").unwrap();
    app.wait_for("Regenerate title").unwrap();
    app.press("id:session-menu-regenerate-1").unwrap();
    app.wait_for("Couldn't regenerate the title. Kept the current title.")
        .unwrap();
    assert!(
        app.screen().texts().iter().any(|text| *text == "Hello"),
        "seed title should remain: {:?}",
        app.screen().texts()
    );
    unsafe {
        std::env::remove_var("NSH_FAKE_TITLE_FAIL");
    }
}

#[test]
fn session_rename_from_menu_persists() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = std::env::temp_dir().join(format!(
        "nsh-agent-ide-session-rename-{}",
        std::process::id()
    ));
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
        std::env::remove_var("NSH_AGENT_IDE_NO_STATE");
        std::env::remove_var("NSH_FAKE_CLAUDE_LOG");
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
    }
    let start = || {
        let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
        config.viewport = Size {
            width: px(1180.0),
            height: px(780.0),
        };
        config.data_dir = Some(data_dir.clone());
        Headless::start(config).expect("start headless app")
    };
    {
        let mut app = start();
        app.on_pick_paths(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        // Send a turn so the session remembers its provider session id.
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake claude.").unwrap();

        app.press("id:session-more-1").unwrap();
        app.wait_for("Rename session").unwrap();
        app.press("Rename session").unwrap();
        app.clear("id:session-rename-input-1").unwrap();
        app.type_text("id:session-rename-input-1", "My Chat")
            .unwrap();
        app.press("id:session-rename-save-1").unwrap();
        app.wait_for("My Chat").unwrap();
        let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
        assert!(
            state.contains("\"title\": \"My Chat\""),
            "title saved: {state}"
        );
        assert!(
            state.contains("\"title_source\": \"user\""),
            "user title source saved: {state}"
        );
        assert!(
            state.contains("\"title_stage\": \"refined\""),
            "user title stage saved: {state}"
        );
    }
    {
        let mut app = start();
        app.wait_for("My Chat").unwrap();
    }
    let _ = std::fs::remove_dir_all(&data_dir);
}
