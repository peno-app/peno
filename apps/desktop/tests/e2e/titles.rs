//! Session title generation, refinement and renaming end-to-end tests.

use super::support::*;
use nsh_app_peno::App;
use nsh_core::prelude::*;
use nsh_engine::EngineConfig;

#[test]
fn manual_regenerate_title_uses_provider_and_persists() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir =
        std::env::temp_dir().join(format!("nsh-peno-title-regen-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log = std::env::temp_dir().join(format!("nsh-peno-title-regen-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log);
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
        prepare_desktop_engine_config(&mut config);
        Headless::start(config).expect("start headless app")
    };
    {
        let mut app = start();
        app.on_open_dialog(vec![project.clone()]).unwrap();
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
        let state = wait_for_state_text(&data_dir, "\"title\": \"Refined fake claude title\"");
        let value: serde_json::Value = serde_json::from_str(&state).unwrap();
        let session = value["workspaces"][0]["sessions"][0].clone();
        assert_eq!(
            session["title"], "Refined fake claude title",
            "regenerated title saved: {state}"
        );
        assert_eq!(session["title_source"], "auto", "{state}");
        assert_eq!(session["title_stage"], "refined", "{state}");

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
        (
            "opencode",
            "Hello, I'm fake opencode.",
            "Idle · $0.012",
            "Refined fake opencode title",
        ),
    ];
    for (tag, greeting, idle, refined) in cases {
        let (mut app, _project, _log) = start_app(&format!("title-{tag}"));
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        open_session_picker(&mut app);
        choose_agent_default(&mut app, tag);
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
    let data_dir = std::env::temp_dir().join(format!("nsh-peno-title-auto-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log = std::env::temp_dir().join(format!("nsh-peno-title-auto-{}.log", std::process::id()));
    let _ = std::fs::remove_file(&log);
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
        prepare_desktop_engine_config(&mut config);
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
        app.on_open_dialog(vec![project.clone()]).unwrap();
        app.wait_for("Open Folder").unwrap();
        app.press("Open Folder").unwrap();
        app.wait_for("New Session").unwrap();
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake claude.").unwrap();
        app.wait_for("Idle · $0.001").unwrap();

        let state = wait_for_state_text(&data_dir, "\"title\": \"Hello\"");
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
        let state = wait_for_state_text(&data_dir, "\"auto_title_summary\": true");
        assert!(state.contains("\"auto_title_summary\": true"), "{state}");
        app.press("id:settings-close").unwrap();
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
        let state = wait_for_state_text(&data_dir, "\"title\": \"Refined fake claude title\"");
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
        app.screen().texts().contains(&"Hello"),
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
    let data_dir =
        std::env::temp_dir().join(format!("nsh-peno-session-rename-{}", std::process::id()));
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
        std::env::set_var("NSH_ANTIGRAVITY_BIN", fake_antigravity());
        std::env::set_var("NSH_COMMAND_CODE_BIN", fake_command_code());
        std::env::set_var("NSH_OPENCODE_BIN", fake_opencode());
        std::env::set_var("NSH_DSH_BIN", fake_dsh());
        std::env::remove_var("NSH_PENO_NO_STATE");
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
        prepare_desktop_engine_config(&mut config);
        Headless::start(config).expect("start headless app")
    };
    {
        let mut app = start();
        app.on_open_dialog(vec![project.clone()]).unwrap();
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
        let state = wait_for_state_text(&data_dir, "\"title\": \"My Chat\"");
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
