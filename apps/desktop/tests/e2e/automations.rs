//! Automations end-to-end: create, run now, open the produced session, and
//! scheduled catch-up after an app restart.

use std::path::{Path, PathBuf};
use std::time::Duration;

use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::Headless;

use nsh_app_native_agent_ide::App;

use super::support::*;

fn start_automation_app(tag: &str) -> (Headless, PathBuf, PathBuf, PathBuf) {
    let data_dir = std::env::temp_dir().join(format!(
        "nsh-agent-ide-automation-{tag}-{}",
        std::process::id()
    ));
    let log = data_dir.join("fake-claude.log");
    let project = data_dir.join("project");
    std::fs::remove_dir_all(&data_dir).unwrap_or_default();
    std::fs::create_dir_all(&project).unwrap();
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::set_var("NSH_PI_BIN", fake_pi());
        std::env::set_var("NSH_CODEX_BIN", fake_codex());
        std::env::set_var("NSH_QODER_BIN", fake_qoder());
        std::env::set_var("NSH_CODEBUDDY_BIN", fake_codebuddy());
        std::env::set_var("NSH_ANTIGRAVITY_BIN", fake_antigravity());
        std::env::set_var("NSH_GIT_BIN", fake_git());
        std::env::remove_var("NSH_AGENT_IDE_NO_STATE");
        std::env::set_var("NSH_AGENT_IDE_HOME", &data_dir);
        std::env::set_var("NSH_FAKE_CLAUDE_LOG", &log);
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
        std::env::remove_var("NSH_FAKE_ACP_LOG");
        std::env::remove_var("NSH_FAKE_CLAUDE_FIRST_DELAY");
        std::env::remove_var("NSH_FAKE_CLAUDE_SLOW");
    }
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
    config.viewport = Size {
        width: px(1180.0),
        height: px(780.0),
    };
    config.data_dir = Some(data_dir.clone());
    let app = Headless::start(config).expect("start headless app");
    (app, data_dir, project, log)
}

fn open_folder(app: &mut Headless, project: &Path) {
    app.on_pick_paths(vec![project.to_path_buf()]).unwrap();
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
}

fn create_automation_via_ui(app: &mut Headless, name: &str, prompt: &str) {
    app.press("id:automations-open").unwrap();
    app.wait_for("id:automations-window").unwrap();
    let node = app
        .screen()
        .accessibility(Some("id:automations-open"))
        .unwrap()
        .unwrap();
    assert!(node.selected, "sidebar entry is highlighted on the page");
    app.press("id:automation-new").unwrap();
    app.wait_for("id:automation-editor-overlay").unwrap();
    app.wait_for("id:automation-name").unwrap();
    app.type_text("id:automation-name", name).unwrap();
    app.type_text("id:automation-prompt", prompt).unwrap();
    app.press("id:automation-save").unwrap();
    app.wait_for_gone("id:automation-editor-overlay", Duration::from_secs(2))
        .unwrap();
    app.wait_for("id:automation-card-1").unwrap();
    app.wait_for(name).unwrap();
}

#[test]
fn create_automation_and_run_now() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, project, _log) = start_automation_app("manual");
    open_folder(&mut app, &project);
    app.press("id:automations-open").unwrap();
    app.wait_for("id:automations-window").unwrap();
    app.wait_for("id:automations-empty").unwrap();
    app.wait_for("id:automations-empty-icon").unwrap();
    // The empty-state entry opens the same modal editor, and closing it keeps
    // the list underneath unchanged.
    app.press("id:automation-empty-create").unwrap();
    app.wait_for("id:automation-editor-overlay").unwrap();
    app.wait_for("id:automation-name").unwrap();
    app.press("id:automation-editor-close").unwrap();
    app.wait_for_gone("id:automation-editor-overlay", Duration::from_secs(2))
        .unwrap();
    app.wait_for("id:automations-empty").unwrap();

    create_automation_via_ui(&mut app, "Nightly Check", "hello from automation");

    let saved = std::fs::read_to_string(data_dir.join("automations.json"))
        .expect("automations.json saved");
    assert!(saved.contains("Nightly Check"), "{saved}");
    assert!(saved.contains("hello from automation"), "{saved}");
    assert!(saved.contains("\"cron\": \"0 9 * * *\""), "{saved}");

    app.press("id:automation-run-1").unwrap();
    app.wait_for("Succeeded").unwrap();
    app.press("Open session").unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for("id:composer-input").unwrap();
    let node = app
        .screen()
        .accessibility(Some("id:automations-open"))
        .unwrap()
        .unwrap();
    assert!(!node.selected, "highlight clears after returning to chat");

    // Clicking the sidebar entry replaces the right pane instead of opening a window.
    app.press("id:automations-open").unwrap();
    app.wait_for("id:automations-window").unwrap();
    app.wait_for("id:automation-card-1").unwrap();
    app.wait_for_gone("id:composer-input", Duration::from_secs(2))
        .unwrap();
    app.wait_for("Open session").unwrap();
    app.press("Open session").unwrap();
    app.wait_for("id:composer-input").unwrap();

    let texts = app.screen().texts();
    assert!(
        texts.iter().any(|text| text.contains("hello from automation")),
        "automation prompt is shown in the session: {texts:?}"
    );
    assert!(
        texts.contains(&"Nightly Check"),
        "session carries the automation name: {texts:?}"
    );
    let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
    assert!(state.contains("\"automation_id\": 1"), "{state}");
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn scheduled_catch_up_runs_after_restart() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, project, log) = start_automation_app("catch-up");
    open_folder(&mut app, &project);
    create_automation_via_ui(&mut app, "Scheduled Check", "scheduled hello");
    drop(app);

    // Rewrite the stored schedule into a missed every-minute occurrence inside
    // the grace window, as if the app had been closed when it was due.
    let path = data_dir.join("automations.json");
    let mut file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    file["automations"][0]["cron"] = serde_json::json!("* * * * *");
    file["automations"][0]["timezone"] = serde_json::json!("UTC");
    file["automations"][0]["next_run_at"] = serde_json::json!(now_ms - 120_000);
    std::fs::write(&path, serde_json::to_string_pretty(&file).unwrap()).unwrap();

    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
    config.viewport = Size {
        width: px(1180.0),
        height: px(780.0),
    };
    config.data_dir = Some(data_dir.clone());
    let mut app = Headless::start(config).expect("restart headless app");
    app.wait_for("Scheduled Check").unwrap();

    app.press("id:automations-open").unwrap();
    app.wait_until(
        "catch-up run recorded as succeeded",
        Duration::from_secs(8),
        |screen| screen.texts().contains(&"Succeeded"),
    )
    .unwrap();
    app.press("Open session").unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts.iter().any(|text| text.contains("scheduled hello")),
        "catch-up prompt is shown: {texts:?}"
    );

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(!logged.trim().is_empty(), "fake claude was launched");
    let saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(
        saved["automations"][0]["next_run_at"].as_u64().unwrap() > now_ms,
        "schedule advanced past the catch-up"
    );
    assert_eq!(saved["runs"][0]["status"], "succeeded");
    assert_eq!(saved["runs"][0]["trigger"], "scheduled");
    let _ = std::fs::remove_dir_all(&data_dir);
}
