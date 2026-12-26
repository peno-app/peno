//! Pi provider end-to-end tests.

use super::super::support::*;
use nsh_app_peno::App;
use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::Headless;
use std::path::PathBuf;

static PI_SESSION_ID: &str = "22222222-3333-4444-8555-666666666666";

fn pi_log(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("nsh-peno-{tag}-{}.log", std::process::id()));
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
    open_session_picker(&mut app);
    app.press("id:agent-option-pi").unwrap();
    wait_for_picker(&mut app, "Agent: Pi");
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
    assert_agent_locked(&mut app);

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    let first = logged.lines().next().unwrap_or("");
    assert!(first.contains("\"--mode\", \"rpc\""), "pi argv: {first}");
    assert!(
        !first.contains("--session"),
        "new session must not resume: {first}"
    );

    // Models of the agent can be picked (and switched mid-session).
    open_session_picker(&mut app);
    app.wait_for("Fake Pi Two").unwrap();
    app.press("model-option-fake/fake-pi-two").unwrap();
    wait_for_picker(&mut app, "Model: Fake Pi Two");
    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("\"set_model\"") && logged.contains("\"fake-pi-two\""),
        "pi set_model log: {logged}"
    );

    // The injected permission-gate extension asks before tool calls.
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Agent question").unwrap();
    app.wait_for("Allow write?").unwrap();
    app.press("Allow once").unwrap();
    app.wait_for("Created note.txt.").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts.contains(&"Processed 2 steps"),
        "consecutive thinking and tool steps form one settled process group: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("1 write")),
        "settled group summary carries action counts: {texts:?}"
    );
    assert!(
        texts.iter().all(|t| *t != "Wrote note.txt"),
        "settled process group starts collapsed: {texts:?}"
    );
    // Expanding the group reveals its member rows and keeps them.
    app.press("Processed 2 steps").unwrap();
    app.wait_for("Wrote note.txt").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .any(|t| t.starts_with("Thought for")),
        "thinking row shows duration: {:?}",
        app.screen().texts()
    );
    // Tool rows stay collapsed until pressed, then reveal their output block.
    app.press("Wrote note.txt").unwrap();
    app.wait_for("File created: note.txt").unwrap();

    // The process group collapses its member rows, and the reader's choice is
    // remembered on the slot across later appends and streaming updates.
    app.press("Processed 2 steps").unwrap();
    app.wait_for_gone("Wrote note.txt", std::time::Duration::from_secs(2))
        .unwrap();

    // Stop a slow turn: Pi receives `abort` and the turn settles as interrupted.
    app.type_text(input_selector(), "slow hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Stop").unwrap();
    app.press("Stop").unwrap();
    app.wait_for("Stopped").unwrap();
    app.wait_for("Send").unwrap();
    assert!(
        app.screen().texts().iter().all(|t| *t != "Wrote note.txt"),
        "collapsed group stays closed after later items arrive: {:?}",
        app.screen().texts()
    );

    app.press("Processed 2 steps").unwrap();
    app.wait_for("Wrote note.txt").unwrap();
}

#[test]
fn pi_only_the_final_answer_gets_a_copy_action() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("pi-copy");
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    app.press("id:agent-option-pi").unwrap();
    app.type_text(input_selector(), "commentary write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Agent question").unwrap();
    app.press("Always allow for this session").unwrap();
    app.wait_for("Created note.txt.").unwrap();
    app.wait_for("label:Copy reply").unwrap();
    let copy_bounds = app
        .screen()
        .layout("label:Copy reply")
        .unwrap()
        .expect("reply copy action is laid out")
        .bounds;
    assert!(
        (copy_bounds.size.width.0 - 24.0).abs() <= 1.0
            && (copy_bounds.size.height.0 - 24.0).abs() <= 1.0,
        "reply copy action should be a compact icon button: {copy_bounds:?}"
    );
    let texts = app.screen().texts();
    assert!(
        texts.contains(&"Checking the note first."),
        "commentary between steps is shown: {texts:?}"
    );
    assert_eq!(
        app.screen().count("label:Copy reply").unwrap(),
        1,
        "only the turn's final answer offers Copy, not commentary: {texts:?}"
    );
    assert!(
        texts.iter().all(|t| *t != "Copy" && *t != "Copied"),
        "the reply copy action should be icon-only: {texts:?}"
    );
    app.press("label:Copy reply").unwrap();
    assert_eq!(
        app.screen().clipboard(),
        Some("Created note.txt."),
        "reply copy action should copy the final answer"
    );
    app.wait_for("label:Copy reply — copied").unwrap();
}

#[test]
fn pi_session_persists_and_resumes_with_session_flag() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = std::env::temp_dir().join(format!("nsh-peno-pi-data-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log1 = std::env::temp_dir().join(format!("nsh-peno-pi-r1-{}.log", std::process::id()));
    let log2 = std::env::temp_dir().join(format!("nsh-peno-pi-r2-{}.log", std::process::id()));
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
        prepare_desktop_engine_config(&mut config);
        Headless::start(config).expect("start headless app")
    };

    // First run: pick Pi, create a session, chat.
    {
        let mut app = start(&log1);
        app.on_open_dialog(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        open_session_picker(&mut app);
        app.press("id:agent-option-pi").unwrap();
        open_session_picker(&mut app);
        app.wait_for("Fake Pi Two").unwrap();
        app.press("model-option-fake/fake-pi-two").unwrap();
        wait_for_picker(&mut app, "Model: Fake Pi Two");
        wait_for_picker(&mut app, "Thinking: Medium");
        open_session_picker(&mut app);
        choose_model_effort_by_click(&mut app, "fake/fake-pi-two", "high");
        wait_for_picker(&mut app, "Thinking: High");
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake pi.").unwrap();
        app.wait_for("Idle · $0.001").unwrap();
    }
    let state = read_state_pretty(&data_dir);
    assert!(state.contains(PI_SESSION_ID), "{state}");
    assert!(state.contains("\"provider\": \"pi\""), "{state}");
    assert!(state.contains("\"title\": \"Hello\""), "{state}");
    assert!(state.contains("\"title_source\": \"auto\""), "{state}");
    assert!(state.contains("\"effort\": \"high\""), "{state}");
    assert!(state.contains("\"id\": \"fake-pi-two\""), "{state}");

    // Second run: same data dir restores the Pi session; next send uses --session <id>.
    {
        peno_daemon::local::shutdown_blocking(&data_dir);
        let mut app = start(&log2);
        app.wait_for("Hello").unwrap();
        wait_for_picker(&mut app, "Model: Fake Pi Two");
        wait_for_picker(&mut app, "Thinking: High");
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
fn pi_thinking_level_switches_live() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("effort-pi");
    let log = pi_log("effort-pi-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    app.press("id:agent-option-pi").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake pi.").unwrap();
    wait_for_picker(&mut app, "Thinking: Medium");

    open_session_picker(&mut app);
    choose_model_effort_by_click(&mut app, "fake/fake-pi-model", "high");
    wait_for_picker(&mut app, "Thinking: High");

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("\"set_thinking_level\"") && logged.contains("\"high\""),
        "pi thinking level log: {logged}"
    );
}
