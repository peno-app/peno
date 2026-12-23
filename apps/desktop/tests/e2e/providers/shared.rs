//! Provider-agnostic selector end-to-end tests.

use super::super::support::*;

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
    app.wait_for("id:model-option-sonnet").unwrap();
    app.press("id:model-option-sonnet").unwrap();
    wait_for_picker(&mut app, "Model: Sonnet");

    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for("Idle · $0.001").unwrap();
    assert_agent_locked(&mut app);

    // Switch mid-session.
    open_session_picker(&mut app);
    app.wait_for("id:model-option-haiku").unwrap();
    app.press("id:model-option-haiku").unwrap();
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
