//! Codex provider end-to-end tests.

use super::super::support::*;
use nsh_app_peno::App;
use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::DialogAnswer;

static CODEX_THREAD_ID: &str = "33333333-4444-4555-8666-777777777777";

fn codex_log(tag: &str) -> TestLog {
    let log = temp_log(tag);
    unsafe {
        std::env::set_var("NSH_FAKE_CODEX_LOG", &log);
    }
    log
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
    choose_agent_default(&mut app, "codex");
    wait_for_picker(&mut app, "Agent: Codex");
    app.wait_for("Permissions: Auto-review").unwrap();

    // Codex offers three modes: default, auto-review and full access.
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-ask").unwrap();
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
    app.press("id:permission-option-ask").unwrap();
    app.wait_for("Permissions: Default permissions").unwrap();
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-auto").unwrap();
    app.press("id:permission-option-auto").unwrap();
    app.wait_for("Permissions: Auto-review").unwrap();

    // Auto-review routes approvals to Codex's native auto reviewer, so the
    // write completes without a host approval bar.
    app.type_text(input_selector(), "please write note")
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
        logged.lines().any(|line| {
            line.contains("\"thread/start\"")
                && line.contains("\"approvalPolicy\": \"on-request\"")
                && line.contains("\"sandbox\": \"workspace-write\"")
                && line.contains("\"approvalsReviewer\": \"auto_review\"")
        }),
        "auto-review policy: {logged}"
    );

    // Tightening back to default permissions switches the live thread to the
    // user reviewer and asks for approval again.
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-ask").unwrap();
    app.press("id:permission-option-ask").unwrap();
    app.wait_for("Permissions: Default permissions").unwrap();
    app.type_text(input_selector(), "please write note again")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Approval required").unwrap();
    app.press("Allow Once").unwrap();
    app.wait_for("Created note.txt.").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after.lines().any(|line| {
            line.contains("\"thread/settings/update\"")
                && line.contains("\"approvalPolicy\": \"on-request\"")
                && line.contains("\"approvalsReviewer\": \"user\"")
                && line.contains("\"sandboxPolicy\": {\"type\": \"readOnly\"}")
        }),
        "default policy live update: {after}"
    );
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
    choose_agent_default(&mut app, "codex");
    wait_for_picker(&mut app, "Agent: Codex");
    app.wait_for("Permissions: Auto-review").unwrap();
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-ask").unwrap();
    app.press("id:permission-option-ask").unwrap();
    app.wait_for("Permissions: Default permissions").unwrap();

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
    app.wait_for("Permissions: Full access").unwrap();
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
        logged.lines().any(|line| {
            line.contains("\"thread/settings/update\"")
                && line.contains("\"approvalPolicy\": \"never\"")
                && line.contains("\"sandboxPolicy\": {\"type\": \"dangerFullAccess\"}")
        }),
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
fn codex_async_questions_render_options_and_reply_as_message() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("codex-async-questions");
    let log = codex_log("codex-async-questions-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "codex");
    wait_for_picker(&mut app, "Agent: Codex");

    app.type_text(input_selector(), "ask async question")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Agent question").unwrap();
    app.wait_for("Which framework (async)?").unwrap();
    app.wait_for("React").unwrap();
    app.press("Vue").unwrap();
    app.wait_for("Async question answered: Vue").unwrap();

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged
            .lines()
            .filter(|line| line.contains("\"turn/start\""))
            .count()
            >= 2,
        "async answer starts a new turn: {logged}"
    );
    assert!(
        logged
            .lines()
            .any(|line| line.contains("\"turn/start\"") && line.contains("\"text\": \"Vue\"")),
        "async answer sent as a user message: {logged}"
    );
}

#[test]
fn codex_session_persists_and_resumes_with_thread_resume() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = temp_dir("codex-data");
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log1 = temp_log("codex-r1");
    let log2 = temp_log("codex-r2");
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
        std::env::remove_var("NSH_FAKE_PI_LOG");
    }
    let start = |log: &std::path::Path| {
        unsafe {
            std::env::set_var("NSH_FAKE_CODEX_LOG", log);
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
        choose_agent_default(&mut app, "codex");
        open_session_picker(&mut app);
        app.wait_for("Fake Codex Two").unwrap();
        app.press("model-option-fake-codex-two").unwrap();
        wait_for_picker(&mut app, "Model: Fake Codex Two");
        wait_for_picker(&mut app, "Thinking: Default");
        open_session_picker(&mut app);
        choose_model_effort_by_click(&mut app, "fake-codex-two", "high");
        wait_for_picker(&mut app, "Thinking: High");
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake codex.").unwrap();
        app.wait_for("Idle").unwrap();
    }
    let state = wait_for_state_text(&data_dir, CODEX_THREAD_ID);
    assert!(state.contains(CODEX_THREAD_ID), "{state}");
    assert!(state.contains("\"provider\": \"codex\""), "{state}");
    assert!(state.contains("\"title\": \"Hello\""), "{state}");
    assert!(state.contains("\"title_source\": \"auto\""), "{state}");
    assert!(state.contains("\"effort\": \"high\""), "{state}");
    assert!(state.contains("\"id\": \"fake-codex-two\""), "{state}");

    {
        peno_daemon::local::shutdown_blocking(&data_dir);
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
fn codex_effort_is_sent_with_turn_start() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("effort-codex");
    let log = codex_log("effort-codex-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "codex");
    open_session_picker(&mut app);
    app.wait_for("Fake Codex Two").unwrap();
    app.press("model-option-fake-codex-two").unwrap();
    wait_for_picker(&mut app, "Model: Fake Codex Two");
    wait_for_picker(&mut app, "Thinking: Default");
    open_session_picker(&mut app);
    choose_model_effort_by_click(&mut app, "fake-codex-two", "high");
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
fn codex_questions_render_options_and_return_answer_arrays() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _claude_log) = start_app("codex-questions");
    let log = codex_log("codex-questions-log");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "codex");
    wait_for_picker(&mut app, "Agent: Codex");

    app.type_text(input_selector(), "ask a question").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Agent question").unwrap();
    app.wait_for("Which framework?").unwrap();
    app.wait_for("UI library").unwrap();
    app.press("Vue").unwrap();
    app.wait_for("Question answered: Vue").unwrap();

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged
            .lines()
            .any(|line| line.contains("\"request\": \"initialize\"")
                && line.contains("\"experimentalApi\": true")),
        "codex opts into experimental API: {logged}"
    );
    assert!(
        logged.contains("\"framework\": {\"answers\": [\"Vue\"]}"),
        "question answer log: {logged}"
    );

    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "ask a question").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Agent question").unwrap();
    app.press("Deny").unwrap();
    app.wait_for("Question declined.").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after[before..].contains("\"answers\": {}"),
        "declined question log: {after}"
    );
}
