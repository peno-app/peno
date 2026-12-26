//! Voice input (dictation) end-to-end tests using nsh-extra's speech fake.

use super::support::*;
use nsh_app_peno::App;
use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::Headless;
use std::path::PathBuf;

fn start_voice_app(tag: &str) -> (Headless, PathBuf, PathBuf) {
    let log = std::env::temp_dir().join(format!("nsh-peno-{tag}-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log);
    let home = std::env::temp_dir().join(format!("nsh-peno-home-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::set_var("NSH_GIT_BIN", fake_git());
        std::env::set_var("NSH_PENO_NO_STATE", "1");
        std::env::set_var("NSH_PENO_HOME", &home);
        std::env::set_var("NSH_FAKE_CLAUDE_LOG", &log);
    }
    let project = std::env::temp_dir().join(format!("nsh-peno-proj-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
    config.viewport = Size {
        width: px(1180.0),
        height: px(780.0),
    };
    config.data_dir = Some(home.clone());
    config.ui_sets = vec![nsh_base::registry(), nsh_extra::registry()];
    let mut app = {
        prepare_desktop_engine_config(&mut config);
        Headless::start(config)
    }
    .expect("start headless app");
    app.on_open_dialog(vec![project.clone()]).unwrap();

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    (app, project, log)
}

#[test]
fn voice_input_streams_into_draft_and_escape_cancels() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_voice_app("voice-input");

    app.wait_for(input_selector()).unwrap();
    app.wait_for("id:composer-voice").unwrap();
    app.type_text(input_selector(), "Hello").unwrap();

    // Start dictation: interim transcript appends to existing draft text.
    app.press("id:composer-voice").unwrap();
    app.wait_for("id:composer-voice-status").unwrap();
    app.call_fake("nsh-extra/speech", "hear", &["world".into()])
        .unwrap();
    assert_eq!(
        app.screen().input_text(input_selector()).unwrap(),
        Some("Hello world")
    );

    // Escape in the composer input cancels and restores the pre-recording draft.
    app.press_key("escape").unwrap();
    app.wait_for_gone(
        "Listening… click mic to finish",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    assert_eq!(
        app.screen().input_text(input_selector()).unwrap(),
        Some("Hello")
    );

    // Second run: click microphone again to finish and keep final transcript.
    app.press("id:composer-voice").unwrap();
    app.wait_for("id:composer-voice-status").unwrap();
    app.call_fake("nsh-extra/speech", "hear", &["cargo build".into()])
        .unwrap();
    assert_eq!(
        app.screen().input_text(input_selector()).unwrap(),
        Some("Hello cargo build")
    );
    app.press("id:composer-voice").unwrap();
    app.wait_for_gone(
        "Listening… click mic to finish",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    assert_eq!(
        app.screen().input_text(input_selector()).unwrap(),
        Some("Hello cargo build")
    );
}

#[test]
fn voice_input_permission_denial_keeps_draft_and_shows_notice() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_voice_app("voice-denied");

    app.wait_for(input_selector()).unwrap();
    app.type_text(input_selector(), "draft").unwrap();
    app.press("id:composer-voice").unwrap();
    app.wait_for("id:composer-voice-status").unwrap();

    app.call_fake("nsh-extra/speech", "end", &["not-allowed".into()])
        .unwrap();
    app.wait_for("id:composer-voice-notice").unwrap();
    app.wait_for("id:composer-voice-open-settings").unwrap();
    assert_eq!(
        app.screen().input_text(input_selector()).unwrap(),
        Some("draft")
    );
    app.press("id:composer-voice-open-settings").unwrap();
    app.wait_for_gone(
        "id:composer-voice-notice",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
}

#[test]
fn settings_can_change_speech_recognition_language() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_voice_app("voice-lang-setting");

    app.press("id:settings-open").unwrap();
    app.wait_for("id:speech-language-select").unwrap();
    app.press("id:speech-language-select").unwrap();
    app.wait_for("id:speech-lang-option-ja-JP").unwrap();
    app.press("id:speech-lang-option-ja-JP").unwrap();

    app.press_key("escape").unwrap();
    app.press_key("escape").unwrap();
    app.wait_for(input_selector()).unwrap();
    app.press("id:composer-voice").unwrap();
    app.wait_for("id:composer-voice-status").unwrap();

    let requests = app.call_fake("nsh-extra/speech", "requests", &[]).unwrap();
    let items = requests.as_array().expect("requests array");
    let last = items.last().expect("one request");
    assert_eq!(
        last.get("lang").and_then(|v| v.as_str()),
        Some("ja-JP"),
        "recognition request should use the language chosen in Settings"
    );
}
