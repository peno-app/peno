//! Drag-and-drop folder creation of workspaces across the main window.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::support::*;
use nsh_app_peno::App;
use nsh_core::platform::Os;
use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::Headless;

fn start_drop_app(tag: &str, persist: bool) -> (Headless, PathBuf, PathBuf) {
    start_drop_app_with_clock(tag, persist, false)
}

fn start_drop_app_with_clock(
    tag: &str,
    persist: bool,
    manual_clock: bool,
) -> (Headless, PathBuf, PathBuf) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "nsh-peno-drop-{tag}-{}-{nanos}",
        std::process::id()
    ));
    let data_dir = root.join("state");
    std::fs::create_dir_all(&data_dir).unwrap();
    let log = root.join("fake-claude.log");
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
        std::env::set_var("NSH_GIT_BIN", fake_git());
        std::env::set_var("NSH_PENO_HOME", &data_dir);
        // EngineConfig below already owns this test's data directory. Do not leak
        // an override into unrelated tests when the full suite runs in parallel.
        std::env::remove_var("NSH_PENO_DAEMON_DIR");
        std::env::set_var("NSH_FAKE_CLAUDE_LOG", &log);
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
        std::env::remove_var("NSH_FAKE_ACP_LOG");
        std::env::remove_var("NSH_FAKE_ACP_FORCE_PERMISSION");
        std::env::remove_var("NSH_FAKE_ACP_REJECT_MODE");
        std::env::remove_var("NSH_FAKE_ACP_BUSY_MODE");
        std::env::remove_var("NSH_FAKE_ACP_AUTH_REQUIRED");
        std::env::remove_var("NSH_FAKE_TITLE_FAIL");
        std::env::remove_var("NSH_FAKE_CLAUDE_FIRST_DELAY");
        std::env::remove_var("NSH_FAKE_CLAUDE_SLOW");
        std::env::remove_var("NSH_FAKE_CLAUDE_TOOL_RESULT_DELAY");
        std::env::remove_var("FX_PERMISSION_MODE");
        std::env::remove_var("FX_MODEL");
        std::env::remove_var("FX_EFFORT");
        std::env::remove_var("FX_HOME");
        if persist {
            std::env::remove_var("NSH_PENO_NO_STATE");
        } else {
            std::env::set_var("NSH_PENO_NO_STATE", "1");
        }
    }
    let mut config = EngineConfig::new(nsh_testing::windowed_root::<App>());
    config.viewport = Size {
        width: px(1180.0),
        height: px(780.0),
    };
    config.data_dir = Some(data_dir.clone());
    config.environment.os = Os::MacOs;
    if manual_clock {
        config.clock = nsh_engine::Clock::manual(SystemTime::UNIX_EPOCH);
    }
    let app = {
        prepare_desktop_engine_config(&mut config);
        Headless::start(config)
    }
    .expect("start headless app");
    (app, data_dir, root)
}

fn stop_drop_app(app: Headless, data_dir: &Path, root: &Path) {
    drop(app);
    peno_daemon::local::shutdown_blocking(data_dir);
    let _ = std::fs::remove_dir_all(root);
}

fn uri_of(path: &Path) -> String {
    url::Url::from_file_path(path).unwrap().to_string()
}

fn persisted_workspace_paths(data_dir: &Path) -> Vec<String> {
    std::fs::read_to_string(data_dir.join("state.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .and_then(|value| {
            value.get("workspaces")?.as_array().map(|list| {
                list.iter()
                    .filter_map(|ws| ws.get("path")?.as_str().map(str::to_owned))
                    .collect()
            })
        })
        .unwrap_or_default()
}

fn wait_for_persisted_workspaces(data_dir: &Path, expected: usize) -> Vec<String> {
    let start = Instant::now();
    loop {
        let paths = persisted_workspace_paths(data_dir);
        if paths.len() == expected {
            return paths;
        }
        assert!(
            start.elapsed() < Duration::from_secs(6),
            "expected {expected} persisted workspaces, found {paths:?}"
        );
        std::thread::sleep(Duration::from_millis(80));
    }
}

#[test]
fn workspace_drop_folder_on_root_adds_workspace_and_persists() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, root) = start_drop_app("root-drop", true);
    let folder = root.join("dropped folder");
    std::fs::create_dir_all(&folder).unwrap();
    let canonical = std::fs::canonicalize(&folder).unwrap();

    app.wait_for("Open Folder").unwrap();
    app.drop_files("id:workspace-drop-root", vec![uri_of(&folder)])
        .unwrap();

    app.wait_for("New Session").unwrap();
    let paths = wait_for_persisted_workspaces(&data_dir, 1);
    assert_eq!(paths, vec![canonical.to_string_lossy().into_owned()]);
    assert!(
        !app.shows("Folders can't be attached"),
        "folder not attached"
    );

    stop_drop_app(app, &data_dir, &root);
}

#[test]
fn workspace_drop_folder_on_composer_with_session_adds_directory_mention() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, root) = start_drop_app("composer-folder", true);
    let folder = root.join("peno dropped 中文");
    let initial = root.join("initial-project");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(&initial).unwrap();

    app.on_open_dialog(vec![initial]).unwrap();
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for(input_selector()).unwrap();
    wait_for_persisted_workspaces(&data_dir, 1);

    app.drop_files("id:composer-card", vec![uri_of(&folder)])
        .unwrap();

    let text = app
        .screen()
        .input_field_text(input_selector())
        .unwrap()
        .unwrap_or("")
        .to_owned();
    assert!(
        text.contains("peno dropped 中文") && text.contains('@'),
        "expected directory mention in composer input, got {text:?}"
    );
    assert!(!app.shows("Folders can't be attached"));
    assert_eq!(
        wait_for_persisted_workspaces(&data_dir, 1).len(),
        1,
        "dropping folder on composer during session must not add workspace"
    );

    stop_drop_app(app, &data_dir, &root);
}

#[test]
fn workspace_drop_folder_on_right_pane_with_session_adds_directory_mention() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, root) = start_drop_app("right-session", true);
    let folder = root.join("right folder");
    let initial = root.join("initial-right");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(&initial).unwrap();

    app.on_open_dialog(vec![initial]).unwrap();
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("id:main-pane").unwrap();
    app.wait_for(input_selector()).unwrap();
    wait_for_persisted_workspaces(&data_dir, 1);

    app.drop_files("id:main-pane", vec![uri_of(&folder)])
        .unwrap();

    let text = app
        .screen()
        .input_field_text(input_selector())
        .unwrap()
        .unwrap_or("")
        .to_owned();
    assert!(
        text.contains("right folder") && text.contains('@'),
        "expected directory mention in message box from right-pane drop, got {text:?}"
    );
    assert_eq!(
        wait_for_persisted_workspaces(&data_dir, 1).len(),
        1,
        "right-pane drop during open session must not create workspace"
    );

    stop_drop_app(app, &data_dir, &root);
}

#[test]
fn workspace_drop_folder_on_sidebar_with_session_adds_workspace() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, root) = start_drop_app("sidebar-session", true);
    let folder = root.join("sidebar-folder");
    let initial = root.join("initial-sidebar");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(&initial).unwrap();

    app.on_open_dialog(vec![initial]).unwrap();
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for(input_selector()).unwrap();
    wait_for_persisted_workspaces(&data_dir, 1);

    app.drop_files("id:sidebar", vec![uri_of(&folder)]).unwrap();

    wait_for_persisted_workspaces(&data_dir, 2);
    app.wait_for("sidebar-folder").unwrap();
    let active = std::fs::read_to_string(data_dir.join("state.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .and_then(|v| v.get("active_workspace").and_then(|i| i.as_u64()));
    assert_eq!(
        active,
        Some(1),
        "sidebar drop switches to the added workspace"
    );

    stop_drop_app(app, &data_dir, &root);
}

#[test]
fn workspace_drop_duplicate_folder_switches_back_and_shows_notice() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, root) = start_drop_app("duplicate", true);
    let folder_a = root.join("alpha-proj");
    let folder_b = root.join("beta-proj");
    std::fs::create_dir_all(&folder_a).unwrap();
    std::fs::create_dir_all(&folder_b).unwrap();

    fn wait_for_active(data_dir: &Path, expected: usize) {
        let start = Instant::now();
        loop {
            let active = std::fs::read_to_string(data_dir.join("state.json"))
                .ok()
                .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
                .and_then(|v| v.get("active_workspace").and_then(|i| i.as_u64()));
            if active == Some(expected as u64) && persisted_workspace_paths(data_dir).len() == 2 {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(6),
                "expected active_workspace={expected} with 2 workspaces, got {active:?}"
            );
            std::thread::sleep(Duration::from_millis(80));
        }
    }

    app.wait_for("Open Folder").unwrap();
    app.drop_files("id:workspace-drop-root", vec![uri_of(&folder_a)])
        .unwrap();
    app.wait_for("New Session").unwrap();
    wait_for_persisted_workspaces(&data_dir, 1);

    app.drop_files("id:sidebar", vec![uri_of(&folder_b)])
        .unwrap();
    wait_for_active(&data_dir, 1);

    app.drop_files("id:sidebar", vec![uri_of(&folder_a)])
        .unwrap();
    app.wait_for("Workspace already open. Switched to it.")
        .unwrap();
    wait_for_active(&data_dir, 0);
    let paths = wait_for_persisted_workspaces(&data_dir, 2);
    assert_eq!(
        paths.len(),
        2,
        "duplicate drop must not add workspace: {paths:?}"
    );

    stop_drop_app(app, &data_dir, &root);
}

#[test]
fn workspace_drop_regular_file_on_composer_still_attaches() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, root) = start_drop_app("file-composer", true);
    let folder = root.join("proj");
    std::fs::create_dir_all(&folder).unwrap();
    let loose = root.join("loose-notes.txt");
    std::fs::write(&loose, b"attachment body").unwrap();

    app.wait_for("Open Folder").unwrap();
    app.drop_files("id:workspace-drop-root", vec![uri_of(&folder)])
        .unwrap();
    app.wait_for("New Session").unwrap();
    app.wait_for(input_selector()).unwrap();

    app.drop_files("id:composer-card", vec![uri_of(&loose)])
        .unwrap();
    app.wait_for("loose-notes.txt").unwrap();
    assert_eq!(wait_for_persisted_workspaces(&data_dir, 1).len(), 1);

    app.drop_files("id:workspace-drop-root", vec![uri_of(&loose)])
        .unwrap();
    app.wait_for("To attach files, drop them on the message box.")
        .unwrap();
    assert_eq!(wait_for_persisted_workspaces(&data_dir, 1).len(), 1);

    stop_drop_app(app, &data_dir, &root);
}

#[test]
fn workspace_drop_multiple_and_mixed_payloads_add_no_workspaces() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, root) = start_drop_app("multi-mixed", true);
    let dir_a = root.join("multi-a");
    let dir_b = root.join("multi-b");
    let initial = root.join("initial-only");
    std::fs::create_dir_all(&dir_a).unwrap();
    std::fs::create_dir_all(&dir_b).unwrap();
    std::fs::create_dir_all(&initial).unwrap();
    let loose = root.join("mixed-loose.txt");
    std::fs::write(&loose, b"loose").unwrap();

    app.wait_for("Open Folder").unwrap();
    app.drop_files(
        "id:workspace-drop-root",
        vec![uri_of(&dir_a), uri_of(&dir_b)],
    )
    .unwrap();
    app.wait_for("Drop one folder at a time.").unwrap();
    app.wait_for("id:workspace-drop-notice").unwrap();
    assert!(persisted_workspace_paths(&data_dir).is_empty());

    app.press("id:workspace-drop-notice-dismiss").unwrap();
    app.wait_for_gone("id:workspace-drop-notice", Duration::from_secs(3))
        .unwrap();

    app.on_open_dialog(vec![initial]).unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.wait_for("id:composer-card").unwrap();
    wait_for_persisted_workspaces(&data_dir, 1);

    app.drop_files("id:composer-card", vec![uri_of(&dir_a), uri_of(&loose)])
        .unwrap();
    app.wait_for("Drop folders and files separately.").unwrap();
    assert!(!app.shows("mixed-loose.txt"), "mixed file not attached");
    assert!(
        !app.shows("multi-a"),
        "partial folder from mixed drop not added: {:?}",
        app.screen().texts()
    );
    assert_eq!(wait_for_persisted_workspaces(&data_dir, 1).len(), 1);

    stop_drop_app(app, &data_dir, &root);
}

#[test]
fn workspace_drop_notice_auto_dismisses_and_ignores_stale_timers() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, root) = start_drop_app_with_clock("notice-timeout", true, true);
    let folder = root.join("notice-folder");
    let other = root.join("notice-other");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(&other).unwrap();

    app.wait_for("Open Folder").unwrap();
    app.drop_files("id:workspace-drop-root", vec![uri_of(&folder)])
        .unwrap();
    app.wait_for("New Session").unwrap();
    wait_for_persisted_workspaces(&data_dir, 1);

    app.pause_clock().unwrap();
    app.drop_files("id:sidebar", vec![uri_of(&folder)]).unwrap();
    app.wait_for("Workspace already open. Switched to it.")
        .unwrap();

    app.run_for(Duration::from_secs(2)).unwrap();
    app.drop_files("id:sidebar", vec![uri_of(&folder), uri_of(&other)])
        .unwrap();
    assert!(
        app.shows("Drop one folder at a time."),
        "second notice must replace the first immediately"
    );

    app.run_for(Duration::from_millis(2500)).unwrap();
    assert!(
        app.shows("Drop one folder at a time."),
        "stale timer from the first notice must not dismiss the second notice"
    );

    app.run_for(Duration::from_millis(1600)).unwrap();
    assert!(
        !app.shows("Drop one folder at a time."),
        "notice must auto-dismiss after its own timeout"
    );

    app.drop_files("id:sidebar", vec![uri_of(&folder)]).unwrap();
    app.wait_for("Workspace already open. Switched to it.")
        .unwrap();
    app.run_for(Duration::from_millis(1000)).unwrap();
    app.press("id:workspace-drop-notice-dismiss").unwrap();
    app.run_for(Duration::from_millis(3500)).unwrap();
    assert!(!app.shows("Workspace already open. Switched to it."));
    app.wait_for_gone("id:workspace-drop-notice", Duration::from_secs(2))
        .unwrap();

    app.resume_clock().unwrap();
    stop_drop_app(app, &data_dir, &root);
}

#[test]
fn workspace_drop_right_pane_mention_focuses_composer_and_places_caret() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, root) = start_drop_app("right-focus", true);
    let folder = root.join("focus dir");
    let initial = root.join("initial-focus");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(&initial).unwrap();

    app.on_open_dialog(vec![initial]).unwrap();
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for(input_selector()).unwrap();
    wait_for_persisted_workspaces(&data_dir, 1);

    app.type_text("id:sidebar-search", "filter").unwrap();
    app.clear_commands();
    app.drop_files("id:main-pane", vec![uri_of(&folder)])
        .unwrap();

    let composer_id = app.screen().id(input_selector()).unwrap();
    let before_type = app
        .screen()
        .input_field_text(input_selector())
        .unwrap()
        .unwrap_or("")
        .to_owned();
    let expected_caret = before_type.encode_utf16().count() as u32;
    assert!(
        before_type.starts_with('@') && before_type.contains("focus dir"),
        "mention must be inserted into composer, got {before_type:?}"
    );
    assert!(
        app.screen().commands().iter().any(|(id, command)| {
            *id == composer_id
                && matches!(
                    command,
                    nsh_core::Command::SetSelection { start, end }
                        if *start == expected_caret && *end == expected_caret
                )
        }),
        "expected SetSelection({expected_caret}) on composer input, got {:?}",
        app.screen().commands()
    );

    app.press_char("Z").unwrap();
    let composer_text = app
        .screen()
        .input_field_text(input_selector())
        .unwrap()
        .unwrap_or("")
        .to_owned();
    assert!(
        composer_text == format!("{before_type}Z"),
        "typed character must land right after the mention caret, got {composer_text:?}"
    );
    assert_eq!(
        app.screen()
            .input_field_text("id:sidebar-search")
            .unwrap()
            .unwrap_or(""),
        "filter",
        "keyboard focus must leave sidebar search and return to composer"
    );

    stop_drop_app(app, &data_dir, &root);
}

#[test]
fn workspace_drop_right_pane_ignored_on_usage_and_automations_pages() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, root) = start_drop_app("right-pages-guard", true);
    let initial = root.join("initial-pages");
    let usage_folder = root.join("usage-page-folder");
    let auto_folder = root.join("auto-page-folder");
    let sidebar_folder = root.join("sidebar-still-works");
    for dir in [&initial, &usage_folder, &auto_folder, &sidebar_folder] {
        std::fs::create_dir_all(dir).unwrap();
    }

    app.on_open_dialog(vec![initial]).unwrap();
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for(input_selector()).unwrap();
    wait_for_persisted_workspaces(&data_dir, 1);

    app.press("id:usage-open").unwrap();
    app.wait_for("id:usage-window").unwrap();
    app.drop_files("id:main-pane", vec![uri_of(&usage_folder)])
        .unwrap();
    app.drop_files(
        "id:main-pane",
        vec![uri_of(&usage_folder), uri_of(&auto_folder)],
    )
    .unwrap();
    app.wait(Duration::from_millis(600)).unwrap();
    assert_eq!(
        persisted_workspace_paths(&data_dir).len(),
        1,
        "right-pane drop on usage page must not create a workspace: {:?}",
        persisted_workspace_paths(&data_dir)
    );
    assert!(
        !app.shows("Drop one folder at a time."),
        "right-pane folder drop feedback must be disabled on usage page"
    );

    app.press("id:automations-open").unwrap();
    app.wait_for("id:automations-window").unwrap();
    app.drop_files("id:main-pane", vec![uri_of(&auto_folder)])
        .unwrap();
    app.wait(Duration::from_millis(600)).unwrap();
    assert_eq!(
        persisted_workspace_paths(&data_dir).len(),
        1,
        "right-pane drop on automations page must not create a workspace"
    );
    assert!(!app.shows("Drop one folder at a time."));

    app.drop_files("id:sidebar", vec![uri_of(&sidebar_folder)])
        .unwrap();
    wait_for_persisted_workspaces(&data_dir, 2);

    stop_drop_app(app, &data_dir, &root);
}

#[test]
fn workspace_drop_is_ignored_while_modal_or_image_viewer_is_open() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, root) = start_drop_app("blocked", false);
    let folder_a = root.join("open-proj");
    let folder_b = root.join("blocked-proj");
    std::fs::create_dir_all(&folder_a).unwrap();
    std::fs::create_dir_all(&folder_b).unwrap();
    let image = root.join("shot.png");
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
    app.drop_files("id:workspace-drop-root", vec![uri_of(&folder_a)])
        .unwrap();
    app.wait_for("New Session").unwrap();

    app.press("id:workspace-more-0").unwrap();
    app.wait_for("Workspace settings").unwrap();
    app.press("Workspace settings").unwrap();
    app.wait_for("Workspace icon").unwrap();

    app.drop_files("id:workspace-drop-root", vec![uri_of(&folder_b)])
        .unwrap();
    app.drop_files("id:sidebar", vec![uri_of(&folder_b)])
        .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        !app.shows("blocked-proj"),
        "drop over modal must not add workspace: {:?}",
        app.screen().texts()
    );
    app.press("id:workspace-settings-close").unwrap();
    app.wait_for_gone("id:workspace-settings-close", Duration::from_secs(3))
        .unwrap();

    app.on_open_dialog(vec![image]).unwrap();
    app.press("id:composer-add").unwrap();
    app.wait_for("id:add-menu-files").unwrap();
    app.press("id:add-menu-files").unwrap();
    app.wait_for("label:Preview image shot.png").unwrap();
    app.press("label:Preview image shot.png").unwrap();
    app.wait_for("id:image-viewer").unwrap();

    app.drop_files("id:workspace-drop-root", vec![uri_of(&folder_b)])
        .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        !app.shows("blocked-proj"),
        "drop over image viewer must not add workspace: {:?}",
        app.screen().texts()
    );

    let extra_file = root.join("blocked-attach.txt");
    std::fs::write(&extra_file, b"should not attach").unwrap();
    app.drop_files("id:composer-card", vec![uri_of(&extra_file)])
        .unwrap();
    assert!(
        !app.shows("blocked-attach.txt"),
        "composer drop while image viewer open must not attach: {:?}",
        app.screen().texts()
    );

    stop_drop_app(app, &data_dir, &root);
}
