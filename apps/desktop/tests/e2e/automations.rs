//! Automations end-to-end: create, run now, open the produced session, and
//! scheduled catch-up after an app restart.

use std::path::{Path, PathBuf};
use std::time::Duration;

use nsh_core::prelude::*;

use super::support::*;

fn start_automation_app(tag: &str) -> (Headless, TestTemp, PathBuf, PathBuf) {
    let data_dir = temp_dir(&format!("automation-{tag}"));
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
        std::env::set_var("NSH_COMMAND_CODE_BIN", fake_command_code());
        std::env::set_var("NSH_OPENCODE_BIN", fake_opencode());
        std::env::set_var("NSH_DSH_BIN", fake_dsh());
        std::env::set_var("NSH_GIT_BIN", fake_git());
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::set_var("NSH_PENO_HOME", &data_dir);
        std::env::set_var("NSH_FAKE_CLAUDE_LOG", &log);
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
        std::env::remove_var("NSH_FAKE_ACP_LOG");
        std::env::remove_var("NSH_FAKE_CLAUDE_FIRST_DELAY");
        std::env::remove_var("NSH_FAKE_CLAUDE_SLOW");
    }
    let mut config = app_config();
    config.environment.os = nsh_core::platform::Os::MacOs;
    config.environment.idiom = nsh_core::platform::Idiom::Desktop;
    config.viewport = Size {
        width: px(1180.0),
        height: px(780.0),
    };
    config.data_dir = Some(data_dir.to_path_buf());
    let app = {
        prepare_desktop_engine_config(&mut config);
        Headless::start(config)
    }
    .expect("start headless app");
    (app, data_dir, project, log)
}

fn open_folder(app: &mut Headless, project: &Path) {
    app.on_open_dialog(vec![project.to_path_buf()]).unwrap();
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
    assert_eq!(
        app.screen().count("role:dialog[New Automation]"),
        Ok(1),
        "automation editor is a named modal dialog"
    );
    app.press("id:automation-editor-close").unwrap();
    app.wait_for_gone("id:automation-editor-overlay", Duration::from_secs(2))
        .unwrap();
    app.wait_for("id:automations-empty").unwrap();
    // Escape closes the same modal editor.
    app.press("id:automation-empty-create").unwrap();
    app.wait_for("id:automation-editor-overlay").unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:automation-editor-overlay", Duration::from_secs(2))
        .unwrap();
    app.wait_for("id:automations-empty").unwrap();

    create_automation_via_ui(&mut app, "Nightly Check", "hello from automation");

    app.wait_for("id:sidebar >> text:Nightly Check").unwrap();
    create_automation_via_ui(&mut app, "Morning Check", "another automation");
    app.wait_for("id:sidebar-automation-2").unwrap();
    app.type_text("id:sidebar-search", "night").unwrap();
    app.wait_for("id:sidebar >> text:1 result").unwrap();
    assert!(!app.screen().matches("id:sidebar-automation-2").unwrap());
    app.press("id:sidebar-automation-1").unwrap();
    assert!(app.screen().selected("id:sidebar-automation-1").unwrap());
    assert!(!app.screen().matches("id:automation-card-2").unwrap());
    app.press("id:sidebar-search-clear").unwrap();
    app.press("id:sidebar-automation-all").unwrap();
    app.wait_for("id:automation-card-2").unwrap();
    // A rename reaches the sidebar row that already exists.
    app.press("id:automation-edit-1").unwrap();
    app.wait_for("id:automation-name").unwrap();
    app.clear("id:automation-name").unwrap();
    app.type_text("id:automation-name", "Nightly Audit")
        .unwrap();
    app.press("id:automation-save").unwrap();
    app.wait_for_gone("id:automation-editor-overlay", Duration::from_secs(2))
        .unwrap();
    app.wait_for("id:sidebar-automation-1 >> text:Nightly Audit")
        .unwrap();
    app.press("id:automation-edit-1").unwrap();
    app.wait_for("id:automation-name").unwrap();
    app.clear("id:automation-name").unwrap();
    app.type_text("id:automation-name", "Nightly Check")
        .unwrap();
    app.press("id:automation-save").unwrap();
    app.wait_for_gone("id:automation-editor-overlay", Duration::from_secs(2))
        .unwrap();
    app.press("id:sidebar-automation-1").unwrap();

    let saved =
        std::fs::read_to_string(data_dir.join("automations.json")).expect("automations.json saved");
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
        texts
            .iter()
            .any(|text| text.contains("hello from automation")),
        "automation prompt is shown in the session: {texts:?}"
    );
    assert!(
        texts.contains(&"Nightly Check"),
        "session carries the automation name: {texts:?}"
    );
    let state = std::fs::read_to_string(data_dir.join("state.json")).expect("state.json saved");
    let value: serde_json::Value = serde_json::from_str(&state).unwrap();
    let sessions = value["workspaces"][0]["sessions"].as_array().unwrap();
    assert!(sessions.iter().any(|s| s["automation_id"] == 1), "{state}");
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn scheduled_catch_up_runs_after_restart() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, project, log) = start_automation_app("catch-up");
    open_folder(&mut app, &project);
    create_automation_via_ui(&mut app, "Scheduled Check", "scheduled hello");
    drop(app);
    stop_daemon(&data_dir);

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

    let mut config = app_config();
    config.environment.os = nsh_core::platform::Os::MacOs;
    config.environment.idiom = nsh_core::platform::Idiom::Desktop;
    config.viewport = Size {
        width: px(1180.0),
        height: px(780.0),
    };
    config.data_dir = Some(data_dir.to_path_buf());
    let mut app = {
        prepare_desktop_engine_config(&mut config);
        Headless::start(config)
    }
    .expect("restart headless app");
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

#[test]
fn automation_thinking_levels_follow_selected_model() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, project, _log) = start_automation_app("effort-model");
    open_folder(&mut app, &project);
    app.press("id:automations-open").unwrap();
    app.wait_for("id:automations-window").unwrap();
    app.press("id:automation-new").unwrap();
    app.wait_for("id:automation-editor-overlay").unwrap();
    app.wait_for("id:automation-name").unwrap();

    app.press("id:automation-agent").unwrap();
    app.wait_for("id:automation-agent-option-codex").unwrap();
    choose_option(&mut app, "id:automation-agent-option-codex");
    app.wait_for("id:automation-effort").unwrap();

    app.press("id:automation-effort").unwrap();
    app.wait_for("id:automation-effort-option-low").unwrap();
    app.wait_for("id:automation-effort-option-high").unwrap();
    let texts = app.screen().texts();
    assert!(
        !texts.iter().any(|text| text.contains("Extra high")),
        "default model has no xhigh option: {texts:?}"
    );
    choose_option(&mut app, "id:automation-effort-option-high");
    app.wait_for("High").unwrap();

    // Switching to a wider model keeps the supported effort and adds its level.
    app.press("id:automation-model").unwrap();
    app.wait_for("id:automation-model-option-fake-codex-two")
        .unwrap();
    choose_option(&mut app, "id:automation-model-option-fake-codex-two");
    app.wait_for("Fake Codex Two").unwrap();
    app.wait_for("High").unwrap();
    app.press("id:automation-effort").unwrap();
    app.wait_for("id:automation-effort-option-xhigh").unwrap();
    choose_option(&mut app, "id:automation-effort-option-xhigh");
    app.wait_for("Extra high").unwrap();

    // A model without thinking levels hides the selector and drops the effort.
    app.press("id:automation-model").unwrap();
    app.wait_for("id:automation-model-option-fake-codex-three")
        .unwrap();
    choose_option(&mut app, "id:automation-model-option-fake-codex-three");
    app.wait_for_gone("id:automation-effort", Duration::from_secs(2))
        .unwrap();
    app.wait_for_gone("Extra high", Duration::from_secs(2))
        .unwrap();

    // Switching to a model with levels again returns to Default, not xhigh.
    app.press("id:automation-model").unwrap();
    app.wait_for("id:automation-model-option-fake-codex-two")
        .unwrap();
    choose_option(&mut app, "id:automation-model-option-fake-codex-two");
    app.wait_for("id:automation-effort").unwrap();
    app.type_text("id:automation-name", "Model effort reset")
        .unwrap();
    app.type_text("id:automation-prompt", "check effort")
        .unwrap();
    app.press("id:automation-save").unwrap();
    app.wait_for_gone("id:automation-editor-overlay", Duration::from_secs(2))
        .unwrap();

    let saved =
        std::fs::read_to_string(data_dir.join("automations.json")).expect("automations.json saved");
    let raw: serde_json::Value = serde_json::from_str(&saved).unwrap();
    assert!(
        raw["automations"][0].get("effort").is_none(),
        "unsupported effort resets to model default: {saved}"
    );
    assert_eq!(raw["automations"][0]["model"]["id"], "fake-codex-two");
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn automation_thinking_levels_follow_qoder_models() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, project, _log) = start_automation_app("qoder-effort-model");
    open_folder(&mut app, &project);
    app.press("id:automations-open").unwrap();
    app.wait_for("id:automations-window").unwrap();
    app.press("id:automation-new").unwrap();
    app.wait_for("id:automation-editor-overlay").unwrap();
    app.wait_for("id:automation-name").unwrap();

    app.press("id:automation-agent").unwrap();
    app.wait_for("id:automation-agent-option-qoder").unwrap();
    choose_option(&mut app, "id:automation-agent-option-qoder");
    app.wait_for("id:automation-effort").unwrap();
    app.press("id:automation-effort").unwrap();
    app.wait_for("id:automation-effort-option-high").unwrap();
    choose_option(&mut app, "id:automation-effort-option-high");
    app.wait_for("High").unwrap();

    // Qoder's non-reasoning model does not advertise thinking levels.
    app.press("id:automation-model").unwrap();
    app.wait_for("id:automation-model-option-fake-qoder-one")
        .unwrap();
    choose_option(&mut app, "id:automation-model-option-fake-qoder-one");
    app.wait_for_gone("id:automation-effort", Duration::from_secs(5))
        .unwrap();

    // Switching back to the reasoning model restores Default, not High.
    app.press("id:automation-model").unwrap();
    app.wait_for("id:automation-model-option-fake-qoder-two")
        .unwrap();
    choose_option(&mut app, "id:automation-model-option-fake-qoder-two");
    app.wait_for("id:automation-effort").unwrap();
    app.type_text("id:automation-name", "Qoder effort reset")
        .unwrap();
    app.type_text("id:automation-prompt", "check qoder effort")
        .unwrap();
    app.press("id:automation-save").unwrap();
    app.wait_for_gone("id:automation-editor-overlay", Duration::from_secs(2))
        .unwrap();

    let saved =
        std::fs::read_to_string(data_dir.join("automations.json")).expect("automations.json saved");
    let raw: serde_json::Value = serde_json::from_str(&saved).unwrap();
    assert!(
        raw["automations"][0].get("effort").is_none(),
        "qoder effort resets when returning to the reasoning model: {saved}"
    );
    assert_eq!(raw["automations"][0]["model"]["id"], "fake-qoder-two");
    let _ = std::fs::remove_dir_all(&data_dir);
}
