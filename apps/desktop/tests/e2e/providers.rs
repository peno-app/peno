//! Provider end-to-end tests: Claude, Pi, Codex, Qoder, CodeBuddy and Antigravity.

use std::path::PathBuf;

use super::support::*;
use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::{DialogAnswer, Headless};
use nsh_app_native_agent_ide::App;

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

    // Tool call + result render as a card and the follow-up text arrives.
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Created note.txt.").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts.iter().any(|t| *t == "Processed 2 steps"),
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
        texts.iter().any(|t| *t == "Checking the note first."),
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
        std::env::set_var("NSH_ANTIGRAVITY_BIN", fake_antigravity());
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
        open_session_picker(&mut app);
        app.press("id:agent-option-pi").unwrap();
        open_session_picker(&mut app);
        app.wait_for("Fake Pi Two").unwrap();
        app.press("model-option-fake/fake-pi-two").unwrap();
        wait_for_picker(&mut app, "Model: Fake Pi Two");
        wait_for_picker(&mut app, "Thinking: Medium");
        open_session_picker(&mut app);
        app.wait_for("High").unwrap();
        app.press("id:effort-option-high").unwrap();
        wait_for_picker(&mut app, "Thinking: High");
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
fn model_selector_lists_and_switches_models_mid_session() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, log) = start_app("models");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // The new session starts on Claude Code and offers no switch after the first message.
    wait_for_picker(&mut app, "Agent: Claude Code");

    // Open the model menu: loads the catalog from the CLI.
    open_session_picker(&mut app);
    app.wait_for("Sonnet").unwrap();
    app.press("Sonnet").unwrap();
    wait_for_picker(&mut app, "Model: Sonnet");

    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for("Idle · $0.001").unwrap();
    assert_agent_locked(&mut app);

    // Switch mid-session.
    open_session_picker(&mut app);
    app.wait_for("Haiku").unwrap();
    app.press("Haiku").unwrap();
    wait_for_picker(&mut app, "Model: Haiku");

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

#[test]
fn claude_permission_modes_launch_with_selected_mode() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, log) = start_app("claude-permissions");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.wait_for("Permissions: Default permissions ▾").unwrap();

    // All four modes are offered.
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-accept-edits").unwrap();
    app.wait_for("id:permission-option-auto").unwrap();
    app.wait_for("id:permission-option-full-access").unwrap();
    app.press("id:permission-option-accept-edits").unwrap();
    app.wait_for("Permissions: Auto accept edits ▾").unwrap();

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
        logged.lines().any(|line| {
            line.contains("\"--permission-mode\", \"acceptEdits\"")
        }),
        "accept edits argv: {logged}"
    );

    // Auto-review resumes the same session with --permission-mode auto.
    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-auto").unwrap();
    app.press("id:permission-option-auto").unwrap();
    app.wait_for("Permissions: Auto-review ▾").unwrap();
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
            line.contains("\"--resume\"")
                && line.contains("\"--permission-mode\", \"auto\"")
        }),
        "auto-review resume argv: {launched}"
    );
}

#[test]
fn codex_permission_modes_switch_and_auto_approve() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("codex-permissions");
    let log = codex_log("codex-permissions-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    app.press("id:agent-option-codex").unwrap();
    wait_for_picker(&mut app, "Agent: Codex");
    app.wait_for("Permissions: Default permissions ▾").unwrap();

    // Codex offers three modes: default, auto-review and full access.
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-auto").unwrap();
    app.wait_for("id:permission-option-full-access").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .all(|text| *text != "Auto accept edits"),
        "Codex should not offer accept edits: {:?}",
        app.screen().texts()
    );
    app.press("id:permission-option-auto").unwrap();
    app.wait_for("Permissions: Auto-review ▾").unwrap();

    // Auto-review routes approvals to Codex's native auto reviewer, so the
    // write completes without a host approval bar.
    app.type_text(input_selector(), "please write note").unwrap();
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
        logged.lines().any(|line| {
            line.contains("\"thread/start\"")
                && line.contains("\"approvalPolicy\": \"on-request\"")
                && line.contains("\"sandbox\": \"workspace-write\"")
                && line.contains("\"approvalsReviewer\": \"auto_review\"")
        }),
        "auto-review policy: {logged}"
    );

    // Tightening back to default permissions resumes with the user reviewer
    // and asks for approval again.
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-ask").unwrap();
    app.press("id:permission-option-ask").unwrap();
    app.wait_for("Permissions: Default permissions ▾").unwrap();
    app.type_text(input_selector(), "please write note again")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Approval required").unwrap();
    app.press("Allow Once").unwrap();
    app.wait_for("Created note.txt.").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after.lines().any(|line| {
            line.contains("\"thread/resume\"")
                && line.contains("\"approvalsReviewer\": \"user\"")
                && line.contains("\"sandbox\": \"read-only\"")
        }),
        "default policy resume: {after}"
    );
}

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
    open_session_picker(&mut app);
    app.press("id:agent-option-codex").unwrap();
    wait_for_picker(&mut app, "Agent: Codex");
    app.wait_for("Permissions: Default permissions ▾").unwrap();

    // Model catalog and switching before the first message.
    open_session_picker(&mut app);
    app.wait_for("Fake Codex Two").unwrap();
    app.press("model-option-fake-codex-two").unwrap();
    wait_for_picker(&mut app, "Model: Fake Codex Two");

    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake codex.").unwrap();
    app.wait_for("Idle").unwrap();
    assert_agent_locked(&mut app);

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
        std::env::set_var("NSH_ANTIGRAVITY_BIN", fake_antigravity());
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
        open_session_picker(&mut app);
        app.press("id:agent-option-codex").unwrap();
        open_session_picker(&mut app);
        app.wait_for("Fake Codex Two").unwrap();
        app.press("model-option-fake-codex-two").unwrap();
        wait_for_picker(&mut app, "Model: Fake Codex Two");
        wait_for_picker(&mut app, "Thinking: Default");
        open_session_picker(&mut app);
        app.wait_for("High").unwrap();
        app.press("id:effort-option-high").unwrap();
        wait_for_picker(&mut app, "Thinking: High");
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
        wait_for_picker(&mut app, "Model: Fake Codex Two");
        wait_for_picker(&mut app, "Thinking: High");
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

#[test]
fn claude_effort_selection_launches_with_effort() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, log) = start_app("effort-claude");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    wait_for_picker(&mut app, "Thinking: Default");
    open_session_picker(&mut app);
    app.wait_for("High").unwrap();
    app.press("id:effort-option-high").unwrap();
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
    app.wait_for("High").unwrap();
    app.press("id:effort-option-high").unwrap();
    wait_for_picker(&mut app, "Thinking: High");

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
    open_session_picker(&mut app);
    app.press("id:agent-option-codex").unwrap();
    open_session_picker(&mut app);
    app.wait_for("Fake Codex Two").unwrap();
    app.press("model-option-fake-codex-two").unwrap();
    wait_for_picker(&mut app, "Model: Fake Codex Two");
    wait_for_picker(&mut app, "Thinking: Default");
    open_session_picker(&mut app);
    app.wait_for("High").unwrap();
    app.press("id:effort-option-high").unwrap();
    wait_for_picker(&mut app, "Thinking: High");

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
    open_session_picker(&mut app);
    app.press("id:agent-option-qoder").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake qoder.").unwrap();
    wait_for_picker(&mut app, "Thinking: Medium");

    open_session_picker(&mut app);
    app.wait_for("High").unwrap();
    app.press("id:effort-option-high").unwrap();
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
    app.press("id:agent-option-qoder").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake qoder.").unwrap();
    wait_for_picker(&mut app, "Thinking: Medium");
    open_session_picker(&mut app);
    app.wait_for("High").unwrap();
    app.press("id:effort-option-high").unwrap();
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
    app.wait_for_gone("id:effort-section", std::time::Duration::from_secs(2))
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
fn switching_agent_selects_its_default_model() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("agent-defaults");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // ACP reports its current model; switching selects it before any pick.
    open_session_picker(&mut app);
    app.press("id:agent-option-qoder").unwrap();
    wait_for_picker(&mut app, "Agent: Qoder");
    wait_for_picker(&mut app, "Model: Fake Qoder Two · 1.50x");

    // Claude's `default` listing row resolves to the listed model it runs.
    open_session_picker(&mut app);
    app.press("id:agent-option-claude").unwrap();
    wait_for_picker(&mut app, "Agent: Claude Code");
    wait_for_picker(&mut app, "Model: Sonnet");

    // Picking another model replaces the default as before.
    open_session_picker(&mut app);
    app.wait_for("id:model-option-haiku").unwrap();
    app.press("model-option-haiku").unwrap();
    wait_for_picker(&mut app, "Model: Haiku");

    // Pi's state reports its active model when the list has no default flag.
    open_session_picker(&mut app);
    app.press("id:agent-option-pi").unwrap();
    wait_for_picker(&mut app, "Agent: Pi");
    wait_for_picker(&mut app, "Model: Fake Pi One");
}



fn acp_log(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("nsh-agent-ide-{tag}-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&path);
    unsafe {
        std::env::set_var("NSH_FAKE_ACP_LOG", &path);
    }
    path
}

const QODER_SESSION_ID: &str = "77777777-1111-4222-8333-444444444444";

#[test]
fn qoder_provider_chats_switches_models_approves_tools_and_stops() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("qoder");
    let log = acp_log("qoder-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    open_session_picker(&mut app);
    app.press("id:agent-option-qoder").unwrap();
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
    app.wait_for("Permissions: Full access ▾").unwrap();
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
fn qoder_permission_modes_switch_natively() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("qoder-permissions");
    let log = acp_log("qoder-permissions-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    app.press("id:agent-option-qoder").unwrap();
    wait_for_picker(&mut app, "Agent: Qoder");
    app.wait_for("Permissions: Default permissions ▾").unwrap();

    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-accept-edits").unwrap();
    app.wait_for("id:permission-option-auto").unwrap();
    app.wait_for("id:permission-option-full-access").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .all(|t| *t != "Don't Ask"),
        "unsupported Qoder mode should stay hidden: {:?}",
        app.screen().texts()
    );
    app.press("id:permission-option-accept-edits").unwrap();
    app.wait_for("Permissions: Auto accept edits ▾").unwrap();

    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Created note.txt.").unwrap();
    app.wait_for("Send").unwrap();
    assert!(
        app.screen().texts().iter().all(|t| *t != "Approval required"),
        "accept-edits should let the agent approve edits: {:?}",
        app.screen().texts()
    );

    app.press("id:permission-select").unwrap();
    app.press("id:permission-option-auto").unwrap();
    app.wait_for("Permissions: Auto-review ▾").unwrap();
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Created note.txt.").unwrap();
    app.wait_for("Send").unwrap();
    assert!(
        app.screen().texts().iter().all(|t| *t != "Approval required"),
        "auto should let the agent approve edits: {:?}",
        app.screen().texts()
    );

    app.on_dialog(|_| DialogAnswer::Press("Enable Full access".into()));
    app.press("id:permission-select").unwrap();
    app.press("id:permission-option-full-access").unwrap();
    app.wait_for("Permissions: Full access ▾").unwrap();
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Created note.txt.").unwrap();
    app.wait_for("Send").unwrap();
    assert!(
        app.screen().texts().iter().all(|t| *t != "Approval required"),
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
    app.press("id:agent-option-qoder").unwrap();
    wait_for_picker(&mut app, "Agent: Qoder");
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake qoder.").unwrap();
    app.wait_for("Idle").unwrap();

    // The agent rejects the mode write: the selector rolls back to the
    // reported mode instead of keeping the optimistic Auto choice.
    app.press("id:permission-select").unwrap();
    app.press("id:permission-option-auto").unwrap();
    app.wait_for("Permissions: Default permissions ▾").unwrap();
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
        std::env::set_var("NSH_ANTIGRAVITY_BIN", fake_antigravity());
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
        open_session_picker(&mut app);
        app.press("id:agent-option-qoder").unwrap();
        open_session_picker(&mut app);
        app.wait_for("Fake Qoder Two").unwrap();
        app.press("model-option-fake-qoder-two").unwrap();
        wait_for_picker(&mut app, "Model: Fake Qoder Two · 1.50x");
        wait_for_picker(&mut app, "Thinking: Medium");
        open_session_picker(&mut app);
        app.wait_for("High").unwrap();
        app.press("id:effort-option-high").unwrap();
        wait_for_picker(&mut app, "Thinking: High");
        app.press("id:permission-select").unwrap();
        app.wait_for("id:permission-option-accept-edits").unwrap();
        app.press("id:permission-option-accept-edits").unwrap();
        app.wait_for("Permissions: Auto accept edits ▾").unwrap();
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
    assert!(state.contains("\"permission_mode\": \"accept-edits\""), "{state}");

    {
        let mut app = start(&log2);
        app.wait_for("Hello").unwrap();
        wait_for_picker(&mut app, "Model: Fake Qoder Two · 1.50x");
        wait_for_picker(&mut app, "Thinking: High");
        app.wait_for("Permissions: Auto accept edits ▾").unwrap();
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
        logged.contains("\"configId\": \"mode\"")
            && logged.contains("\"value\": \"acceptEdits\""),
        "qoder resume permission mode: {logged}"
    );
    let _ = std::fs::remove_dir_all(&data_dir);
}

const CODEBUDDY_SESSION_ID: &str = "77777777-1111-4222-8333-444444444444";

#[test]
fn codebuddy_provider_chats_switches_models_approves_legacy_tools_and_stops() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("codebuddy");
    let log = acp_log("codebuddy-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    open_session_picker(&mut app);
    app.press("id:agent-option-codebuddy").unwrap();
    wait_for_picker(&mut app, "Agent: CodeBuddy");
    app.wait_for("Permissions: Default permissions ▾").unwrap();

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
    app.press("id:agent-option-codebuddy").unwrap();
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Approval required").unwrap();
    app.press("Deny").unwrap();
    app.wait_for("Okay, cancelled the write.").unwrap();
    let denied_texts = app.screen().texts();
    assert!(
        denied_texts.iter().any(|t| *t == "Processed 2 steps"),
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
fn codebuddy_permission_modes_switch_natively() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("codebuddy-permissions");
    let log = acp_log("codebuddy-permissions-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    app.press("id:agent-option-codebuddy").unwrap();
    wait_for_picker(&mut app, "Agent: CodeBuddy");
    app.wait_for("Permissions: Default permissions ▾").unwrap();

    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-accept-edits").unwrap();
    app.wait_for("id:permission-option-auto").unwrap();
    app.wait_for("id:permission-option-full-access").unwrap();
    assert!(
        app.screen().texts().iter().all(|t| {
            *t != "Don't Ask" && *t != "Plan" && *t != "Bypass Permissions"
        }),
        "provider-native extra modes should stay hidden: {:?}",
        app.screen().texts()
    );
    app.press("id:permission-option-accept-edits").unwrap();
    app.wait_for("Permissions: Auto accept edits ▾").unwrap();

    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Created note.txt.").unwrap();
    app.wait_for("Send").unwrap();
    assert!(
        app.screen().texts().iter().all(|t| *t != "Approval required"),
        "accept-edits should let the agent approve edits: {:?}",
        app.screen().texts()
    );

    app.press("id:permission-select").unwrap();
    app.press("id:permission-option-auto").unwrap();
    app.wait_for("Permissions: Auto-review ▾").unwrap();
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Created note.txt.").unwrap();
    app.wait_for("Send").unwrap();
    assert!(
        app.screen().texts().iter().all(|t| *t != "Approval required"),
        "auto should let the agent approve edits: {:?}",
        app.screen().texts()
    );

    app.on_dialog(|_| DialogAnswer::Press("Enable Full access".into()));
    app.press("id:permission-select").unwrap();
    app.press("id:permission-option-full-access").unwrap();
    app.wait_for("Permissions: Full access ▾").unwrap();
    app.type_text(input_selector(), "please write note.txt")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Created note.txt.").unwrap();
    app.wait_for("Send").unwrap();
    assert!(
        app.screen().texts().iter().all(|t| *t != "Approval required"),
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
        std::env::set_var("NSH_ANTIGRAVITY_BIN", fake_antigravity());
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
        open_session_picker(&mut app);
        app.press("id:agent-option-codebuddy").unwrap();
        open_session_picker(&mut app);
        app.wait_for("Fake CB Two").unwrap();
        app.press("model-option-fake-cb-two").unwrap();
        wait_for_picker(&mut app, "Model: Fake CB Two · 1.20x");
        wait_for_picker(&mut app, "Thinking: Medium");
        open_session_picker(&mut app);
        app.wait_for("High").unwrap();
        app.press("id:effort-option-high").unwrap();
        wait_for_picker(&mut app, "Thinking: High");
        app.press("id:permission-select").unwrap();
        app.wait_for("id:permission-option-auto").unwrap();
        app.press("id:permission-option-auto").unwrap();
        app.wait_for("Permissions: Auto-review ▾").unwrap();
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
    assert!(state.contains("\"permission_mode\": \"auto\""), "{state}");

    {
        let mut app = start(&log2);
        app.wait_for("Hello").unwrap();
        wait_for_picker(&mut app, "Model: Fake CB Two · 1.20x");
        wait_for_picker(&mut app, "Thinking: High");
        app.wait_for("Permissions: Auto-review ▾").unwrap();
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
    app.press("id:agent-option-antigravity").unwrap();
    wait_for_picker(&mut app, "Agent: Antigravity");
    app.wait_for("Permissions: Default permissions ▾").unwrap();

    // All four modes come from the agent's ACP mode catalog.
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-accept-edits").unwrap();
    app.wait_for("id:permission-option-auto").unwrap();
    app.wait_for("id:permission-option-full-access").unwrap();
    app.press("id:permission-option-accept-edits").unwrap();
    app.wait_for("Permissions: Auto accept edits ▾").unwrap();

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
    app.wait_for("Permissions: Auto-review ▾").unwrap();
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
    app.wait_for("Permissions: Full access ▾").unwrap();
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
    app.press("id:agent-option-antigravity").unwrap();
    wait_for_picker(&mut app, "Agent: Antigravity");
    app.wait_for("Permissions: Default permissions ▾").unwrap();

    // Models and reasoning effort come from ACP config options.
    open_session_picker(&mut app);
    app.wait_for("Fake Agy Two").unwrap();
    app.press("model-option-fake-agy-two").unwrap();
    wait_for_picker(&mut app, "Model: Fake Agy Two");
    wait_for_picker(&mut app, "Thinking: Medium");
    open_session_picker(&mut app);
    app.wait_for("High").unwrap();
    app.press("id:effort-option-high").unwrap();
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
    app.press("id:agent-option-antigravity").unwrap();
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
    let data_dir = std::env::temp_dir().join(format!(
        "nsh-agent-ide-antigravity-data-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log1 = std::env::temp_dir().join(format!(
        "nsh-agent-ide-antigravity-r1-{}.log",
        std::process::id()
    ));
    let log2 = std::env::temp_dir().join(format!(
        "nsh-agent-ide-antigravity-r2-{}.log",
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
        std::env::set_var("NSH_ANTIGRAVITY_BIN", fake_antigravity());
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
        open_session_picker(&mut app);
        app.press("id:agent-option-antigravity").unwrap();
        open_session_picker(&mut app);
        app.wait_for("Fake Agy Two").unwrap();
        app.press("model-option-fake-agy-two").unwrap();
        wait_for_picker(&mut app, "Model: Fake Agy Two");
        wait_for_picker(&mut app, "Thinking: Medium");
        open_session_picker(&mut app);
        app.wait_for("High").unwrap();
        app.press("id:effort-option-high").unwrap();
        wait_for_picker(&mut app, "Thinking: High");
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake antigravity.").unwrap();
        app.wait_for("Idle").unwrap();
    }
    let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
    assert!(state.contains(ANTIGRAVITY_SESSION_ID), "{state}");
    assert!(state.contains("\"provider\": \"antigravity\""), "{state}");
    assert!(state.contains("\"title\": \"Hello\""), "{state}");
    assert!(state.contains("\"title_source\": \"auto\""), "{state}");
    assert!(state.contains("\"effort\": \"high\""), "{state}");
    assert!(state.contains("\"name\": \"Fake Agy Two\""), "{state}");

    {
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
