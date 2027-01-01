//! Local bots end-to-end: create a bot, chat with its hidden preamble,
//! restart, edit its docs and delete it.

use nsh_core::prelude::*;
use nsh_testing::DialogAnswer;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::support::*;

fn start_bot_app(tag: &str) -> (Headless, TestTemp, PathBuf, PathBuf) {
    let data_dir = temp_dir(&format!("bots-{tag}"));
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
        std::env::set_var("NSH_FX_BIN", fake_fx());
        std::env::set_var("NSH_GIT_BIN", fake_git());
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::set_var("NSH_PENO_HOME", &data_dir);
        std::env::set_var("NSH_FAKE_CLAUDE_LOG", &log);
        std::env::remove_var("NSH_FAKE_PI_LOG");
        std::env::remove_var("NSH_FAKE_CODEX_LOG");
        std::env::remove_var("NSH_FAKE_ACP_LOG");
        std::env::remove_var("NSH_FAKE_TITLE_FAIL");
        std::env::remove_var("NSH_FAKE_CLAUDE_FIRST_DELAY");
        std::env::remove_var("NSH_FAKE_CLAUDE_SLOW");
    }
    let app = start_headless(&data_dir);
    (app, data_dir, project, log)
}

fn start_headless(data_dir: &Path) -> Headless {
    let mut config = app_config();
    config.environment.os = nsh_core::platform::Os::MacOs;
    config.environment.idiom = nsh_core::platform::Idiom::Desktop;
    config.viewport = Size {
        width: px(1180.0),
        height: px(780.0),
    };
    config.data_dir = Some(data_dir.to_path_buf());
    prepare_desktop_engine_config(&mut config);
    Headless::start(config).expect("start headless app")
}

fn open_folder(app: &mut Headless, project: &Path) {
    app.on_open_dialog(vec![project.to_path_buf()]).unwrap();
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
}

fn open_new_bot(app: &mut Headless) {
    app.press("id:bots-open").unwrap();
    app.press("id:bot-new").unwrap();
    app.wait_for("id:bot-settings").unwrap();
    app.wait_for("id:bot-name").unwrap();
}

fn claude_user_texts(log: &Path) -> Vec<String> {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|value| {
            let content = value.get("user")?.get("content")?;
            let text = content
                .as_array()?
                .iter()
                .filter_map(|block| block.get("text")?.as_str())
                .collect::<Vec<_>>()
                .join("");
            (!text.is_empty()).then_some(text)
        })
        .collect()
}

fn wait_for_user_text(_app: &mut Headless, log: &Path, needle: &str) {
    let started = std::time::Instant::now();
    while !claude_user_texts(log)
        .iter()
        .any(|text| text.contains(needle))
    {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "fake claude never received `{needle}`: {:?}",
            claude_user_texts(log)
        );
        std::thread::sleep(Duration::from_millis(30));
    }
}

/// The newest session launch's directory. Background model probes share the
/// log and run from the home directory, so they are skipped.
fn last_claude_cwd(log: &Path) -> Option<String> {
    let home = std::env::var("HOME").ok();
    std::fs::read_to_string(log)
        .ok()?
        .lines()
        .rev()
        .find_map(|line| {
            let value: serde_json::Value = serde_json::from_str(line).ok()?;
            let cwd = value.get("cwd")?.as_str()?;
            (Some(cwd) != home.as_deref()).then(|| cwd.to_owned())
        })
}

fn wait_for_state(_app: &mut Headless, data_dir: &Path, needle: &str) {
    let started = std::time::Instant::now();
    loop {
        let state = read_state_pretty(data_dir);
        if state.contains(needle) {
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "state never contained `{needle}`: {state}"
        );
        std::thread::sleep(Duration::from_millis(30));
    }
}

// The input can mount before NSH applies the restored session's controlled value.
// Match the field itself, not a sidebar title containing the same draft text.
fn wait_for_draft(app: &mut Headless, expected: &str) -> Result<(), String> {
    app.wait_until(
        "composer draft restored",
        Duration::from_secs(5),
        |screen| screen.input_field_text(input_selector()).ok().flatten() == Some(expected),
    )
}

#[test]
fn bot_tab_keeps_search_and_chat_separate_from_project_sessions() -> Result<(), String> {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, project, _) = start_bot_app("navigation");
    open_folder(&mut app, &project);
    app.type_text(input_selector(), "Project draft")?;
    wait_for_draft(&mut app, "Project draft")?;
    app.type_text("id:sidebar-search", "Project")?;
    assert!(!app.shows("id:bot-new"));
    app.press("id:sidebar-hide")?;
    app.press("id:automations-open")?;
    app.press("id:bots-open")?;
    app.wait_for("id:bots-welcome")?;
    assert!(app.screen().selected("id:bots-open")?);
    assert!(!app.screen().selected("id:automations-open")?);
    assert!(!app.shows("id:workspaces-section"));
    assert!(!app.shows(input_selector()));
    assert_eq!(
        app.screen().input_field_text("id:sidebar-search")?,
        Some("")
    );

    app.press("id:bot-new")?;
    app.type_text("id:bot-name", "Scout")?;
    app.type_text("id:bot-summary", "Watch CI")?;
    app.press("id:bot-save")?;
    // Saving publishes the directory row before the separate open_bot RPC finishes.
    app.wait_for_gone("id:bot-settings", Duration::from_secs(5))?;
    app.wait_for("id:bot-row-1")?;
    app.wait_for(input_selector())?;
    app.type_text(input_selector(), "Bot draft")?;
    wait_for_draft(&mut app, "Bot draft")?;
    app.type_text("id:sidebar-search", "Project")?;
    app.wait_for("No matches")?;
    app.press("id:sidebar-search-empty-clear")?;
    app.type_text("id:sidebar-search", "watch ci")?;
    app.wait_for("1 result")?;
    assert!(app.screen().selected("id:bot-row-1")?);

    app.press("id:sessions-open")?;
    app.wait_for("id:workspaces-section")?;
    wait_for_draft(&mut app, "Project draft")?;
    assert!(!app.screen().matches("id:bot-row-1")?);
    assert_eq!(
        app.screen().input_field_text("id:sidebar-search")?,
        Some("Project")
    );
    app.press("id:usage-open")?;
    app.press("id:bots-open")?;
    app.wait_for("id:bot-row-1")?;
    wait_for_draft(&mut app, "Bot draft")?;
    assert!(!app.screen().matches("id:usage-window")?);
    assert_eq!(
        app.screen().input_field_text("id:sidebar-search")?,
        Some("watch ci")
    );
    let _ = std::fs::remove_dir_all(&data_dir);
    Ok(())
}

#[test]
fn bot_settings_is_a_modal_dialog_that_closes_on_escape() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, project, _log) = start_bot_app("modal");
    open_folder(&mut app, &project);

    app.press("id:bots-open").unwrap();
    app.wait_for("id:bots-welcome").unwrap();
    app.press("id:bot-empty-create").unwrap();
    app.wait_for("id:bot-settings").unwrap();
    assert_eq!(
        app.screen().count("role:dialog[New Bot]"),
        Ok(1),
        "bot settings opens as a named modal dialog"
    );

    app.press_key("escape").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn bot_preamble_is_hidden_and_survives_restart_and_delete() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, project, log) = start_bot_app("flow");
    open_folder(&mut app, &project);

    open_new_bot(&mut app);
    app.type_text("id:bot-name", "Scout").unwrap();
    app.type_text("id:bot-summary", "Watch CI").unwrap();
    app.clear("id:bot-soul").unwrap();
    app.type_text("id:bot-soul", "Always answer in haiku.")
        .unwrap();
    app.clear("id:bot-memory").unwrap();
    app.type_text("id:bot-memory", "User likes terse answers.")
        .unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();

    // The bot's own files and index are written on disk.
    assert_eq!(
        std::fs::read_to_string(data_dir.join("bots/1/SOUL.md")).unwrap(),
        "Always answer in haiku."
    );
    assert_eq!(
        std::fs::read_to_string(data_dir.join("bots/1/MEMORY.md")).unwrap(),
        "User likes terse answers."
    );
    let bots_json = std::fs::read_to_string(data_dir.join("bots.json")).unwrap();
    assert!(bots_json.contains("\"name\": \"Scout\""), "{bots_json}");
    assert!(
        bots_json.contains("\"summary\": \"Watch CI\""),
        "{bots_json}"
    );
    assert!(bots_json.contains("\"avatar\": \"bunny\""), "{bots_json}");

    app.wait_for("id:composer-input").unwrap();
    app.wait_for("id:bot-row-1").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    wait_for_user_text(&mut app, &log, "hello");

    let first = claude_user_texts(&log)
        .into_iter()
        .find(|text| text.contains("hello"))
        .expect("first turn text");
    assert!(first.contains("You are \"Scout\""), "{first}");
    let home = std::fs::canonicalize(data_dir.join("bots/1")).unwrap();
    assert!(
        first.contains(&format!("Bot home: {}", home.display())),
        "{first}"
    );
    assert!(
        first.contains("<SOUL.md>\nAlways answer in haiku.\n</SOUL.md>"),
        "{first}"
    );
    assert!(
        first.contains("<MEMORY.md>\nUser likes terse answers.\n</MEMORY.md>"),
        "{first}"
    );
    assert!(first.ends_with("--- User message ---\nhello"), "{first}");

    // The timeline only shows the user's own message, not the preamble.
    let texts = app.screen().texts();
    assert!(
        texts.iter().any(|text| text.contains("hello")),
        "user message visible: {texts:?}"
    );
    assert!(
        !texts
            .iter()
            .any(|text| text.contains("Always answer in haiku.")),
        "preamble stays hidden from the timeline: {texts:?}"
    );

    // A bot has one Home chat: there is no new-chat action, and follow-up
    // turns in the same chat still receive the preamble.
    assert!(
        app.screen()
            .accessibility(Some("id:bot-new-chat-1"))
            .unwrap()
            .is_none(),
        "bots do not expose a new-chat action"
    );
    app.type_text(input_selector(), "hello second").unwrap();
    app.submit(input_selector()).unwrap();
    wait_for_user_text(&mut app, &log, "hello second");
    app.wait_until("second bot reply", Duration::from_secs(5), |screen| {
        screen
            .texts()
            .iter()
            .filter(|text| **text == "Hello, I'm fake claude.")
            .count()
            >= 2
    })
    .unwrap();
    let second = claude_user_texts(&log)
        .into_iter()
        .find(|text| text.contains("hello second"))
        .expect("second turn text");
    assert!(second.contains("Always answer in haiku."), "{second}");
    assert!(
        second.ends_with("--- User message ---\nhello second"),
        "{second}"
    );

    // Restarting restores the bot and its Home chat.
    drop(app);
    let mut app = start_headless(&data_dir);
    app.wait_for("id:bot-row-1").unwrap();
    app.wait_for("Scout").unwrap();
    app.press("id:bot-row-1").unwrap();
    app.wait_for("id:composer-input").unwrap();

    // Editing docs in settings writes them back and affects the next turn.
    app.press("id:bot-settings-1").unwrap();
    app.wait_for("id:bot-settings").unwrap();
    app.press("id:bot-avatar-bear").unwrap();
    app.clear("id:bot-soul").unwrap();
    app.type_text("id:bot-soul", "Always answer with a single word.")
        .unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(data_dir.join("bots/1/SOUL.md")).unwrap(),
        "Always answer with a single word."
    );
    let bots_json = std::fs::read_to_string(data_dir.join("bots.json")).unwrap();
    assert!(bots_json.contains("\"avatar\": \"bear\""), "{bots_json}");

    app.type_text(input_selector(), "hello after restart")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    wait_for_user_text(&mut app, &log, "hello after restart");
    let third = claude_user_texts(&log)
        .into_iter()
        .find(|text| text.contains("hello after restart"))
        .expect("third turn text");
    assert!(
        third.contains("Always answer with a single word."),
        "{third}"
    );

    let state = wait_for_state_where(&data_dir, "one bot home session", |state| {
        state.matches("\"bot_id\": 1").count() == 1
            && state.matches("\"bot_home\": true").count() == 1
    });
    assert_eq!(
        state.matches("\"bot_id\": 1").count(),
        1,
        "a bot has exactly one session: {state}"
    );
    assert_eq!(
        state.matches("\"bot_home\": true").count(),
        1,
        "reopening the bot does not create another Home chat: {state}"
    );

    // Deleting the bot removes its chats, index entry and home folder.
    app.on_dialog(|_| DialogAnswer::Press("Delete".into()));
    app.press("id:bot-settings-1").unwrap();
    app.wait_for("id:bot-settings").unwrap();
    app.press("id:bot-delete").unwrap();
    app.wait_for_gone("id:bot-row-1", Duration::from_secs(3))
        .unwrap();
    assert!(!data_dir.join("bots/1").exists());
    let bots_json = std::fs::read_to_string(data_dir.join("bots.json")).unwrap();
    assert!(bots_json.contains("\"bots\": []"), "{bots_json}");
    let state = wait_for_state_without(&data_dir, "\"bot_id\": 1");
    assert!(!state.contains("\"bot_id\": 1"), "{state}");

    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn disabled_bot_blocks_turns_until_reenabled() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, project, log) = start_bot_app("disabled");
    open_folder(&mut app, &project);

    open_new_bot(&mut app);
    app.type_text("id:bot-name", "Offbot").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();
    app.wait_for("id:composer-input").unwrap();
    app.type_text(input_selector(), "hello first").unwrap();
    app.submit(input_selector()).unwrap();
    wait_for_user_text(&mut app, &log, "hello first");
    let before = claude_user_texts(&log).len();

    app.press("id:bot-settings-1").unwrap();
    app.wait_for("id:bot-settings").unwrap();
    app.press("id:bot-enabled").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();
    let bots_json = std::fs::read_to_string(data_dir.join("bots.json")).unwrap();
    assert!(bots_json.contains("\"enabled\": false"), "{bots_json}");

    app.type_text(input_selector(), "hello blocked").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("This bot is turned off. Turn it on in Bot settings.")
        .unwrap();
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(
        claude_user_texts(&log).len(),
        before,
        "a disabled bot never reaches the provider"
    );

    app.press("id:bot-settings-1").unwrap();
    app.wait_for("id:bot-settings").unwrap();
    app.press("id:bot-enabled").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();
    app.type_text(input_selector(), "hello enabled").unwrap();
    app.submit(input_selector()).unwrap();
    wait_for_user_text(&mut app, &log, "hello enabled");

    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn reopening_a_project_after_a_standalone_bot_selects_the_project() -> Result<(), String> {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _data_dir, project, _) = start_bot_app("reopen-project");
    app.wait_for("id:workspace-welcome")?;
    open_new_bot(&mut app);
    app.type_text("id:bot-name", "Solo")?;
    app.press("id:bot-save")?;
    // Saving publishes the directory row before the separate open_bot RPC finishes.
    app.wait_for_gone("id:bot-settings", Duration::from_secs(5))?;
    app.wait_for("id:bot-row-1")?;
    app.wait_for(input_selector())?;
    app.press("id:sessions-open")?;
    app.wait_for("id:workspace-welcome")?;
    app.on_open_dialog(vec![project.clone()])?;
    app.press("id:welcome-open-folder")?;
    app.wait_for("id:main-pane >> text:project")?;
    app.press("id:bots-open")?;
    app.wait_for("id:bot-row-1")?;
    app.wait_for(input_selector())?;
    app.on_open_dialog(vec![project])?;
    app.press_key("cmd+o")?;
    app.wait_for("id:sidebar >> text:Sessions")?;
    app.wait_for("id:main-pane >> text:project")?;
    app.wait_for(input_selector())?;
    assert!(!app.screen().matches("id:workspace-toggle-2")?);
    Ok(())
}

#[test]
fn standalone_bot_runs_in_its_home_without_a_workspace() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, _project, log) = start_bot_app("standalone");

    // No folder is open: a standalone bot lives in its own home workspace.
    app.wait_for("Open Folder").unwrap();
    open_new_bot(&mut app);
    app.type_text("id:bot-name", "Solo").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();
    app.wait_for("id:composer-input").unwrap();
    app.wait_for("id:bot-row-1").unwrap();

    app.type_text(input_selector(), "hello standalone").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    wait_for_user_text(&mut app, &log, "hello standalone");

    let expected = std::fs::canonicalize(data_dir.join("bots/1")).unwrap();
    let cwd = last_claude_cwd(&log).expect("provider cwd");
    assert_eq!(PathBuf::from(cwd), expected);

    wait_for_state(&mut app, &data_dir, "\"bot_id\": 1");
    let bots_json = std::fs::read_to_string(data_dir.join("bots.json")).unwrap();
    assert!(
        bots_json.contains("\"workspace_path\": \"\""),
        "{bots_json}"
    );
    let state = wait_for_state_where(&data_dir, "one bound bot home session", |state| {
        state.matches("\"bot_owner\": 1").count() == 1
            && state.matches("\"bot_id\": 1").count() == 1
            && state.matches("\"bot_home\": true").count() == 1
    });
    assert_eq!(state.matches("\"bot_owner\": 1").count(), 1, "{state}");
    assert_eq!(state.matches("\"bot_id\": 1").count(), 1, "{state}");
    assert_eq!(state.matches("\"bot_home\": true").count(), 1, "{state}");

    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn binding_a_workspace_retargets_the_single_home_chat() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, project, log) = start_bot_app("workspace");
    open_folder(&mut app, &project);

    open_new_bot(&mut app);
    app.type_text("id:bot-name", "Mover").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();
    app.wait_for("id:composer-input").unwrap();
    app.type_text(input_selector(), "hello before bind")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    wait_for_user_text(&mut app, &log, "hello before bind");
    wait_for_state(&mut app, &data_dir, "\"bot_id\": 1");
    let home = std::fs::canonicalize(data_dir.join("bots/1")).unwrap();
    assert_eq!(
        PathBuf::from(last_claude_cwd(&log).expect("home cwd")),
        home
    );

    app.press("id:bot-settings-1").unwrap();
    app.wait_for("id:bot-settings").unwrap();
    app.press("id:bot-workspace").unwrap();
    app.wait_for("id:bot-workspace-option-1").unwrap();
    app.press("id:bot-workspace-option-1").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();

    let project_path = std::fs::canonicalize(&project).unwrap();
    let bots_json = std::fs::read_to_string(data_dir.join("bots.json")).unwrap();
    assert!(
        bots_json.contains(&project_path.to_string_lossy().to_string()),
        "{bots_json}"
    );
    let state = wait_for_state_where(&data_dir, "binding keeps one bot home session", |state| {
        state.matches("\"bot_owner\": 1").count() == 1
            && state.matches("\"bot_id\": 1").count() == 1
            && state.matches("\"bot_home\": true").count() == 1
    });
    assert_eq!(state.matches("\"bot_owner\": 1").count(), 1, "{state}");
    assert_eq!(
        state.matches("\"bot_id\": 1").count(),
        1,
        "binding keeps a single Home chat: {state}"
    );
    assert_eq!(state.matches("\"bot_home\": true").count(), 1, "{state}");

    app.wait_for("id:composer-input").unwrap();
    app.type_text(input_selector(), "hello after bind").unwrap();
    app.submit(input_selector()).unwrap();
    wait_for_user_text(&mut app, &log, "hello after bind");
    app.wait_until("second bot reply", Duration::from_secs(5), |screen| {
        screen
            .texts()
            .iter()
            .filter(|text| **text == "Hello, I'm fake claude.")
            .count()
            >= 2
    })
    .unwrap();
    assert_eq!(
        PathBuf::from(last_claude_cwd(&log).expect("bound cwd")),
        project_path
    );

    let _ = std::fs::remove_dir_all(&data_dir);
}

fn claude_launches(log: &Path) -> Vec<Vec<String>> {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|value| {
            let argv = value.get("argv")?.as_array()?;
            Some(
                argv.iter()
                    .filter_map(|arg| arg.as_str().map(str::to_owned))
                    .collect::<Vec<_>>(),
            )
        })
        .collect()
}

fn bot_home_session(data_dir: &Path) -> serde_json::Value {
    let state: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(data_dir.join("state.json")).unwrap())
            .unwrap();
    state["workspaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|workspace| workspace["bot_owner"] == 1)
        .and_then(|workspace| workspace["sessions"].as_array())
        .and_then(|sessions| sessions.iter().find(|session| session["bot_home"] == true))
        .cloned()
        .expect("bot home session saved")
}

#[test]
fn editing_bot_defaults_and_name_updates_the_home_chat() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, project, log) = start_bot_app("defaults");
    open_folder(&mut app, &project);

    open_new_bot(&mut app);
    app.type_text("id:bot-name", "Scout").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();
    app.wait_for("id:composer-input").unwrap();
    app.type_text(input_selector(), "hello before settings")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    wait_for_user_text(&mut app, &log, "hello before settings");
    wait_for_state(&mut app, &data_dir, "\"bot_home\": true");
    assert_eq!(bot_home_session(&data_dir)["permission_mode"], "auto");

    // Switching the bot's default permission mode must re-configure the
    // existing Home chat and spawn its next process with the new mode.
    app.on_dialog(|_| DialogAnswer::Press("Enable Full access".into()));
    app.press("id:bot-settings-1").unwrap();
    app.wait_for("id:bot-settings").unwrap();
    app.press("id:bot-permission").unwrap();
    app.wait_for("id:bot-permission-option-full-access")
        .unwrap();
    app.press("id:bot-permission-option-full-access").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();
    wait_for_state(&mut app, &data_dir, "\"permission_mode\": \"full-access\"");
    assert_eq!(
        bot_home_session(&data_dir)["permission_mode"],
        "full-access"
    );

    app.type_text(input_selector(), "hello after settings")
        .unwrap();
    app.submit(input_selector()).unwrap();
    wait_for_user_text(&mut app, &log, "hello after settings");
    let last = claude_launches(&log).pop().expect("claude launch logged");
    let flag = last
        .iter()
        .position(|arg| arg == "--permission-mode")
        .expect("--permission-mode in argv");
    assert_eq!(last[flag + 1], "bypassPermissions", "{last:?}");

    // Renaming the bot also renames its Home chat title.
    app.press("id:bot-settings-1").unwrap();
    app.wait_for("id:bot-settings").unwrap();
    app.clear("id:bot-name").unwrap();
    app.type_text("id:bot-name", "Renamed").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();
    wait_for_state(&mut app, &data_dir, "\"title\": \"Renamed\"");
    assert_eq!(bot_home_session(&data_dir)["title"], "Renamed");

    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn missing_bound_workspace_blocks_turns_but_settings_still_save() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, project, log) = start_bot_app("missing-workspace");
    open_folder(&mut app, &project);

    open_new_bot(&mut app);
    app.type_text("id:bot-name", "Bound").unwrap();
    app.press("id:bot-workspace").unwrap();
    app.wait_for("id:bot-workspace-option-1").unwrap();
    app.press("id:bot-workspace-option-1").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();
    app.wait_for("id:composer-input").unwrap();

    std::fs::remove_dir_all(&project).unwrap();

    app.type_text(input_selector(), "hello missing workspace")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for(
        "The workspace bound to this bot is unavailable. Pick another workspace in Bot settings.",
    )
    .unwrap();
    assert!(
        !claude_user_texts(&log)
            .iter()
            .any(|text| text.contains("hello missing workspace")),
        "blocked turn must not reach the agent: {:?}",
        claude_user_texts(&log)
    );

    app.press("id:bot-settings-1").unwrap();
    app.wait_for("id:bot-settings").unwrap();
    app.clear("id:bot-name").unwrap();
    app.type_text("id:bot-name", "Updated").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();
    let bots_json = std::fs::read_to_string(data_dir.join("bots.json")).unwrap();
    assert!(bots_json.contains("\"name\": \"Updated\""), "{bots_json}");

    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn bot_settings_save_while_its_agent_is_disabled() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, project, log) = start_bot_app("disabled-agent");
    open_folder(&mut app, &project);

    open_new_bot(&mut app);
    app.type_text("id:bot-name", "ClaudeOnly").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();
    drop(app);

    let state_path = data_dir.join("state.json");
    let mut state: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&state_path).unwrap()).unwrap();
    state["disabled_agents"] = serde_json::json!(["claude"]);
    std::fs::write(&state_path, serde_json::to_string_pretty(&state).unwrap()).unwrap();

    let mut app = start_headless(&data_dir);
    app.wait_for("id:bot-row-1").unwrap();
    app.press("id:bot-settings-1").unwrap();
    app.wait_for("id:bot-settings").unwrap();
    app.clear("id:bot-name").unwrap();
    app.type_text("id:bot-name", "Still Claude").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();
    let bots_json = std::fs::read_to_string(data_dir.join("bots.json")).unwrap();
    assert!(
        bots_json.contains("\"name\": \"Still Claude\""),
        "{bots_json}"
    );
    assert!(
        bots_json.contains("\"provider\": \"claude\""),
        "{bots_json}"
    );
    assert_eq!(claude_user_texts(&log).len(), 0);

    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn switching_bot_agent_to_pi_updates_existing_home_chat() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, project, log) = start_bot_app("switch-pi");
    open_folder(&mut app, &project);
    let pi_log = data_dir.join("fake-pi.log");
    unsafe {
        std::env::set_var("NSH_FAKE_PI_LOG", &pi_log);
    }

    open_new_bot(&mut app);
    app.type_text("id:bot-name", "Switcher").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();
    app.wait_for("id:composer-input").unwrap();
    app.type_text(input_selector(), "hello before switch")
        .unwrap();
    app.submit(input_selector()).unwrap();
    wait_for_user_text(&mut app, &log, "hello before switch");
    wait_for_state(&mut app, &data_dir, "\"bot_home\": true");

    app.press("id:bot-settings-1").unwrap();
    app.wait_for("id:bot-settings").unwrap();
    app.press("id:bot-agent").unwrap();
    app.wait_for("id:bot-agent-option-pi").unwrap();
    app.press("id:bot-agent-option-pi").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();

    app.type_text(input_selector(), "hello after switch")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake pi.").unwrap();
    wait_for_state(&mut app, &data_dir, "\"provider\": \"pi\"");
    assert_eq!(bot_home_session(&data_dir)["provider"], "pi");
    let pi_log_text = std::fs::read_to_string(&pi_log).unwrap_or_default();
    assert!(
        !pi_log_text.contains("hello before switch") && pi_log_text.contains("\"prompt\""),
        "fake pi handled the switched turn: {pi_log_text}"
    );

    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn deleting_active_bot_does_not_activate_another_hidden_bot_workspace() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, _project, _log) = start_bot_app("delete-active");
    app.wait_for("Open Folder").unwrap();

    open_new_bot(&mut app);
    app.type_text("id:bot-name", "First").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();

    open_new_bot(&mut app);
    app.type_text("id:bot-name", "Second").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();
    app.wait_for("id:bot-row-2").unwrap();

    app.on_dialog(|_| DialogAnswer::Press("Delete".into()));
    app.press("id:bot-settings-2").unwrap();
    app.wait_for("id:bot-settings").unwrap();
    app.press("id:bot-delete").unwrap();
    app.wait_for_gone("id:bot-row-2", Duration::from_secs(3))
        .unwrap();

    let state = wait_for_state_where(
        &data_dir,
        "deleting active bot clears active workspace",
        |state| {
            state.contains("\"active_workspace\": null")
                && state.contains("\"bot_owner\": 1")
                && !state.contains("\"bot_owner\": 2")
        },
    );
    assert!(
        state.contains("\"active_workspace\": null"),
        "no hidden bot workspace becomes active: {state}"
    );
    assert!(state.contains("\"bot_owner\": 1"), "{state}");

    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn corrupt_bots_json_backs_up_and_keeps_bot_sessions() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, project, log) = start_bot_app("corrupt");
    open_folder(&mut app, &project);

    open_new_bot(&mut app);
    app.type_text("id:bot-name", "Scout").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();
    app.wait_for("id:composer-input").unwrap();
    app.type_text(input_selector(), "hello corrupt").unwrap();
    app.submit(input_selector()).unwrap();
    wait_for_user_text(&mut app, &log, "hello corrupt");
    wait_for_state(&mut app, &data_dir, "\"bot_home\": true");
    drop(app);
    peno_daemon::local::shutdown_blocking(&data_dir);

    std::fs::write(data_dir.join("bots.json"), "{broken").unwrap();
    let mut app = start_headless(&data_dir);
    app.wait_for("Scout").unwrap();
    app.wait_for_gone("id:bot-row-1", Duration::from_secs(2))
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(data_dir.join("bots.json.corrupt")).unwrap(),
        "{broken"
    );
    let texts = app.screen().texts();
    assert!(
        texts.iter().any(|text| text.contains("Scout")),
        "demoted workspace keeps the bot chat visible: {texts:?}"
    );

    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn bootstrap_keeps_orphan_bot_sessions_in_regular_workspaces() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (app, data_dir, project, _log) = start_bot_app("orphan-session");
    drop(app);
    peno_daemon::local::shutdown_blocking(&data_dir);
    let project = std::fs::canonicalize(&project).unwrap();
    let state = serde_json::json!({
        "workspaces": [{
            "path": project.to_string_lossy(),
            "sessions": [{
                "provider": "claude",
                "id": "11111111-2222-4333-8444-555555555555",
                "title": "Orphan Chat",
                "title_source": "user",
                "title_stage": "refined",
                "updated_at": 123,
                "bot_id": 99,
            }],
        }],
        "active_workspace": 0,
    });
    std::fs::write(
        data_dir.join("state.json"),
        serde_json::to_string_pretty(&state).unwrap(),
    )
    .unwrap();

    let mut app = start_headless(&data_dir);
    app.wait_for("Orphan Chat").unwrap();

    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn bot_name_and_summary_validation_rejects_bad_input() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, _project, _log) = start_bot_app("validation");
    app.wait_for("Open Folder").unwrap();

    open_new_bot(&mut app);
    app.type_text("id:bot-name", &"x".repeat(65)).unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for("Bot names must be 64 characters or fewer.")
        .unwrap();
    app.wait_for("id:bot-settings").unwrap();

    app.clear("id:bot-name").unwrap();
    app.type_text("id:bot-name", "Good").unwrap();
    let long_summary = "x".repeat(281);
    app.type_text("id:bot-summary", &long_summary).unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for("Bot summaries must be 280 characters or fewer.")
        .unwrap();

    app.clear("id:bot-summary").unwrap();
    app.type_text("id:bot-summary", "Fits").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();
    let bots_json = std::fs::read_to_string(data_dir.join("bots.json")).unwrap();
    assert!(bots_json.contains("\"name\": \"Good\""), "{bots_json}");
    assert!(bots_json.contains("\"summary\": \"Fits\""), "{bots_json}");

    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn bot_doc_counter_warns_when_over_prompt_limit() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, project, _log) = start_bot_app("doc-limit");
    open_folder(&mut app, &project);

    open_new_bot(&mut app);
    app.type_text("id:bot-name", "Scout").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();

    std::fs::write(data_dir.join("bots/1/SOUL.md"), "x".repeat(16_005)).unwrap();
    app.press("id:bot-settings-1").unwrap();
    app.wait_for("id:bot-settings").unwrap();
    app.wait_for("id:bot-soul-count").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts.iter().any(|text| text.contains("16005 / 16000")
            && text.contains("Only the first 16,000 characters are sent.")),
        "over-limit doc shows a warning: {texts:?}"
    );

    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn disabling_bot_stops_its_running_turn() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, data_dir, _project, _log) = start_bot_app("disable-stop");
    app.wait_for("Open Folder").unwrap();
    unsafe {
        std::env::set_var("NSH_FAKE_CLAUDE_SLOW", "0.25");
    }

    open_new_bot(&mut app);
    app.type_text("id:bot-name", "Busy").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();
    app.wait_for("id:composer-input").unwrap();
    app.type_text(input_selector(), "hello slow turn").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Stop").unwrap();

    app.press("id:bot-settings-1").unwrap();
    app.wait_for("id:bot-settings").unwrap();
    app.press("id:bot-enabled").unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();
    app.wait_for("Stopped").unwrap();
    app.wait_for("Send").unwrap();

    unsafe {
        std::env::remove_var("NSH_FAKE_CLAUDE_SLOW");
    }
    let _ = std::fs::remove_dir_all(&data_dir);
}

struct HomeGuard(Option<std::ffi::OsString>);

impl Drop for HomeGuard {
    fn drop(&mut self) {
        match self.0.take() {
            Some(home) => unsafe { std::env::set_var("HOME", home) },
            None => unsafe { std::env::remove_var("HOME") },
        }
    }
}

#[test]
fn reloaded_bot_history_hides_the_preamble() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fake_home = temp_dir("bots-history-home");
    let _ = std::fs::remove_dir_all(&fake_home);
    std::fs::create_dir_all(&fake_home).unwrap();
    let _home_guard = HomeGuard(std::env::var_os("HOME"));
    unsafe {
        std::env::set_var("HOME", &fake_home);
    }
    let (mut app, data_dir, project, log) = start_bot_app("history");
    open_folder(&mut app, &project);

    open_new_bot(&mut app);
    app.type_text("id:bot-name", "Scout").unwrap();
    app.clear("id:bot-soul").unwrap();
    app.type_text("id:bot-soul", "Always answer in haiku.")
        .unwrap();
    app.clear("id:bot-memory").unwrap();
    app.type_text("id:bot-memory", "User likes terse answers.")
        .unwrap();
    app.press("id:bot-save").unwrap();
    app.wait_for_gone("id:bot-settings", Duration::from_secs(2))
        .unwrap();
    app.wait_for("id:composer-input").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    wait_for_user_text(&mut app, &log, "hello");
    app.wait_for("Hello, I'm fake claude.").unwrap();

    let provider_text = claude_user_texts(&log)
        .into_iter()
        .find(|text| text.contains("--- User message ---\nhello"))
        .expect("provider prompt");
    assert!(provider_text.contains("Always answer in haiku."));
    let cwd = last_claude_cwd(&log).expect("provider cwd");
    let encoded: String = cwd
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let transcript_dir = fake_home.join(".claude").join("projects").join(encoded);
    std::fs::create_dir_all(&transcript_dir).unwrap();
    let transcript = transcript_dir.join("11111111-2222-4333-8444-555555555555.jsonl");
    let lines = [
        serde_json::json!({
            "type": "user",
            "message": {
                "role": "user",
                "content": [{"type": "text", "text": provider_text}],
            },
        })
        .to_string(),
        serde_json::json!({
            "type": "assistant",
            "message": {
                "id": "m1",
                "role": "assistant",
                "content": [{"type": "text", "text": "Hello, I'm fake claude."}],
            },
        })
        .to_string(),
    ];
    std::fs::write(&transcript, lines.join("\n")).unwrap();
    drop(app);

    // Reopening the bot loads the provider transcript; the injected preamble
    // must not surface as part of the user's message.
    let mut app = start_headless(&data_dir);
    app.wait_for("id:bot-row-1").unwrap();
    app.press("id:bot-row-1").unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts.iter().any(|text| text.contains("hello")),
        "user message restored: {texts:?}"
    );
    assert!(
        !texts.iter().any(|text| {
            text.contains("Always answer in haiku.")
                || text.contains("User likes terse answers.")
                || text.contains("You are \"Scout\"")
                || text.contains("<SOUL.md>")
        }),
        "preamble stays hidden after reload: {texts:?}"
    );

    let _ = std::fs::remove_dir_all(&data_dir);
    let _ = std::fs::remove_dir_all(&fake_home);
}
