//! Claude provider end-to-end tests.

use super::super::support::*;

#[test]
fn claude_permission_modes_launch_with_selected_mode() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, log) = start_app("claude-permissions");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.wait_for("Permissions: Default permissions").unwrap();

    // All four modes are offered.
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-accept-edits").unwrap();
    app.wait_for("id:permission-option-auto").unwrap();
    app.wait_for("id:permission-option-full-access").unwrap();
    app.press("id:permission-option-accept-edits").unwrap();
    app.wait_for("Permissions: Auto accept edits").unwrap();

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
        logged
            .lines()
            .any(|line| { line.contains("\"--permission-mode\", \"acceptEdits\"") }),
        "accept edits argv: {logged}"
    );

    // Auto-review resumes the same session with --permission-mode auto.
    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.press("id:permission-select").unwrap();
    app.wait_for("id:permission-option-auto").unwrap();
    app.press("id:permission-option-auto").unwrap();
    app.wait_for("Permissions: Auto-review").unwrap();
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
            line.contains("\"--resume\"") && line.contains("\"--permission-mode\", \"auto\"")
        }),
        "auto-review resume argv: {launched}"
    );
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
    choose_model_effort_by_click(&mut app, "sonnet", "high");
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
fn claude_questions_render_options_and_answer_through_updated_input() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, log) = start_app("claude-questions");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    app.type_text(input_selector(), "ask a question").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Agent question").unwrap();
    app.wait_for("Which framework?").unwrap();
    app.wait_for("UI library").unwrap();
    app.press("Vue").unwrap();
    app.wait_for("Question answered: Vue").unwrap();

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("\"control\": \"ask_user_question\""),
        "question response log: {logged}"
    );
    assert!(
        logged.contains("\"answers\": {\"Which framework?\": \"Vue\"}"),
        "answers keyed by question text: {logged}"
    );
    assert!(
        logged.contains("\"updatedInput\": {")
            && logged.contains("\"question\": \"Which framework?\""),
        "original questions echoed in updatedInput: {logged}"
    );

    let before = std::fs::read_to_string(&log).unwrap_or_default().len();
    app.type_text(input_selector(), "ask a question").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Agent question").unwrap();
    app.press("Deny").unwrap();
    app.wait_for("Question declined.").unwrap();
    let after = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after[before..].contains("\"behavior\": \"deny\""),
        "declined question log: {after}"
    );
}
