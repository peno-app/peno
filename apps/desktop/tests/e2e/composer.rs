//! Composer, attachments, timeline rendering and image viewer end-to-end tests.

use super::support::*;
use nsh_testing::Headless;
use nsh_core::prelude::*;

#[test]
fn composer_shows_git_branch_and_context_usage() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project, _log) = start_app("status-strip");

    // Create the repo metadata after opening; the branch is refreshed when
    // the next turn finishes (and whenever the window regains focus).
    std::fs::create_dir_all(project.join(".git")).unwrap();
    std::fs::write(project.join(".git/HEAD"), "ref: refs/heads/feat/composer\n").unwrap();

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();

    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for("feat/composer").unwrap();
    // fake-claude reports 12,500 context tokens of a 200,000 window -> 6%.
    app.wait_for("6%").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts.contains(&"feat/composer"),
        "branch chip: {texts:?}"
    );
    assert!(
        texts.contains(&"6%"),
        "context percent: {texts:?}"
    );
}

#[test]
fn composer_shows_workspace_name_left_of_branch() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project, _log) = start_app("composer-workspace");
    let folder = project
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();

    std::fs::create_dir_all(project.join(".git")).unwrap();
    std::fs::write(project.join(".git/HEAD"), "ref: refs/heads/feat/composer\n").unwrap();

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for("feat/composer").unwrap();

    app.wait_for("id:composer-workspace").unwrap();
    let bounds = |app: &Headless, selector: &str| {
        app.screen()
            .layout(selector)
            .unwrap_or_else(|error| panic!("layout {selector}: {error}"))
            .unwrap_or_else(|| panic!("{selector} is laid out"))
            .bounds
    };
    let workspace = bounds(&app, "id:composer-workspace");
    let branch = bounds(&app, "id:composer-git-branch");
    assert!(
        workspace.origin.x.0 + workspace.size.width.0 <= branch.origin.x.0 + 1.0,
        "workspace chip should sit left of the branch chip: {workspace:?} {branch:?}"
    );
    let workspace_name = |app: &Headless| {
        app.screen()
            .accessibility(Some("id:composer-workspace"))
            .unwrap()
            .expect("workspace chip in accessibility tree")
            .name
    };
    assert!(
        workspace_name(&app).contains(&folder),
        "workspace chip should show the workspace folder name: {} / {folder}",
        workspace_name(&app)
    );

    // Renaming the workspace updates the composer chip.
    app.press("id:workspace-more-0").unwrap();
    app.wait_for("Rename").unwrap();
    app.press("Rename").unwrap();
    app.wait_for("Save").unwrap();
    app.clear("id:workspace-rename-input").unwrap();
    app.type_text("id:workspace-rename-input", "Renamed Project")
        .unwrap();
    app.press("Save").unwrap();
    app.wait_for("Renamed Project").unwrap();
    assert!(
        workspace_name(&app).contains("Renamed Project"),
        "workspace chip should follow workspace renames: {}",
        workspace_name(&app)
    );
}

#[test]
fn status_chips_show_rich_tooltips_on_hover() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) =
        start_app_with_os("status-tooltips", Some(nsh_core::platform::Os::MacOs));

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for("Idle · $0.001").unwrap();

    app.hover("id:composer-context-usage").unwrap();
    app.wait(std::time::Duration::from_millis(450)).unwrap();
    app.wait_for("id:context-usage-tooltip").unwrap();
    let tooltip = app
        .screen()
        .layout("id:context-usage-tooltip")
        .unwrap()
        .expect("context tooltip is laid out")
        .bounds;
    assert!(
        (tooltip.size.width.0 - 268.0).abs() <= 1.0,
        "context tooltip width: {tooltip:?}"
    );
    let chip = app
        .screen()
        .layout("id:composer-context-usage")
        .unwrap()
        .expect("context chip is laid out")
        .bounds;
    let tooltip_right = tooltip.origin.x.0 + tooltip.size.width.0;
    let chip_right = chip.origin.x.0 + chip.size.width.0;
    assert!(
        (tooltip_right - chip_right).abs() <= 2.0,
        "context tooltip should align its right edge with the chip: {tooltip:?} {chip:?}"
    );
    let tooltip_bottom = tooltip.origin.y.0 + tooltip.size.height.0;
    assert!(
        (chip.origin.y.0 - tooltip_bottom - 8.0).abs() <= 2.0,
        "context tooltip should sit 8pt above the chip: {tooltip:?} {chip:?}"
    );
    let texts = app.screen().texts();
    for expected in [
        "Context usage",
        "6%",
        "12.5K / 200.0K tokens",
        "Used",
        "12.5K tokens",
        "Window",
        "200.0K tokens",
        "Remaining",
        "187.5K tokens (94%)",
    ] {
        assert!(
            texts.contains(&expected),
            "context tooltip missing {expected:?}: {texts:?}"
        );
    }

    app.hover("id:composer-token-speed").unwrap();
    app.wait(std::time::Duration::from_millis(450)).unwrap();
    app.wait_for("id:token-speed-tooltip").unwrap();
    let texts = app.screen().texts();
    for expected in [
        "Token speed",
        "2000 tok/s",
        "Average",
        "2000 tok/s · 1 turns",
        "Peak",
        "Cost",
        "$0.001",
        "Session",
        "12.5K total tokens",
        "In",
        "12.0K",
        "Out",
        "500",
    ] {
        assert!(
            texts.contains(&expected),
            "token speed tooltip missing {expected:?}: {texts:?}"
        );
    }
    assert!(
        texts
            .iter()
            .any(|text| text.starts_with("Last turn · 500 output tokens · ")),
        "token speed tooltip missing last-turn summary: {texts:?}"
    );
}

#[test]
fn assistant_markdown_code_blocks_render_with_header() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("code-block");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.type_text(input_selector(), "codeblock").unwrap();
    app.submit(input_selector()).unwrap();

    app.wait_for("Here is the code:").unwrap();
    app.wait_for("Idle · $0.001").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts.contains(&"rust"),
        "code block language label: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.contains("main") || t.contains("println")),
        "highlighted code content: {texts:?}"
    );
    assert!(
        texts.contains(&"Copy"),
        "code block copy button: {texts:?}"
    );
}

#[test]
fn token_speed_is_shown_for_completed_turns() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("token-speed");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();

    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for("Idle · $0.001").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts.iter().any(|t| t.contains("tok/s")),
        "token speed chip or turn footer: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("500 out")),
        "turn output token count: {texts:?}"
    );
    assert!(
        texts.contains(&"2000 tok/s"),
        "speed chip: {texts:?}"
    );
}

#[test]
fn composer_local_slash_commands_and_model_menu() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("slash-local");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // `/help` executes locally without starting a turn.
    app.type_text(input_selector(), "/help").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for(
        "Available commands:\n/help — Show available commands\n/context — Show current context usage\n/clear — Start a fresh session\n/model — Choose the model\nType @ to mention a workspace file.",
    )
    .unwrap();

    // `/context` answers locally.
    app.type_text(input_selector(), "/context").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("No context data yet — send a message first.")
        .unwrap();

    // `/model` opens the model menu instead of sending.
    app.type_text(input_selector(), "/model").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Default (recommended)").unwrap();
}

#[test]
fn composer_has_compact_top_padding_icon_send_and_right_aligned_selectors() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("composer-layout");
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.wait_for("id:composer-send").unwrap();

    let bounds = |app: &Headless, selector: &str| {
        app.screen()
            .layout(selector)
            .unwrap_or_else(|error| panic!("layout {selector}: {error}"))
            .unwrap_or_else(|| panic!("{selector} is laid out"))
            .bounds
    };
    let card = bounds(&app, "id:composer-card");
    let input = bounds(&app, "id:composer-input");
    let attach = bounds(&app, "id:composer-attach");
    let picker = bounds(&app, "id:session-config-picker");
    let send = bounds(&app, "id:composer-send");

    // The input area owns the card's top and side padding so clicks above or
    // beside the text still enter editing, while the native input fills the
    // text box.
    let right = |b: &Bounds<Points>| b.origin.x.0 + b.size.width.0;
    let area = bounds(&app, "id:composer-input-area");
    let area_top_gap = area.origin.y.0 - card.origin.y.0;
    assert!(
        area_top_gap <= 2.0,
        "composer input area should reach the card top: gap {area_top_gap}"
    );
    let area_left_gap = area.origin.x.0 - card.origin.x.0;
    let area_right_gap = right(&card) - right(&area);
    assert!(
        area_left_gap <= 2.0 && area_right_gap <= 2.0,
        "composer input area should span the card width: left {area_left_gap}, right {area_right_gap}"
    );
    assert!(
        (input.origin.y.0 - area.origin.y.0 - 12.0).abs() <= 1.5,
        "composer text should start 12pt below the card top: {area:?} {input:?}"
    );
    assert!(
        (input.origin.x.0 - area.origin.x.0 - 16.0).abs() <= 1.5,
        "composer text should sit 16pt from the side: {area:?} {input:?}"
    );
    assert!(
        area.size.height.0 >= input.size.height.0 + 43.0,
        "composer input area should include its vertical padding: {area:?} {input:?}"
    );

    // The combined configuration pill sits immediately left of Send.
    assert!(attach.origin.x.0 < picker.origin.x.0, "{attach:?} {picker:?}");
    assert!(right(&picker) <= send.origin.x.0, "{picker:?} {send:?}");
    assert!(
        send.origin.x.0 - right(&picker) <= 10.0,
        "configuration picker should hug the send button: {picker:?} {send:?}"
    );
    assert!(
        (picker.size.height.0 - 30.0).abs() <= 2.0,
        "configuration picker should be a compact pill: {picker:?}"
    );
    assert!(
        (right(&send) - (card.origin.x.0 + card.size.width.0 - 15.0)).abs() <= 2.0,
        "send button should sit at the card's right edge: {card:?} {send:?}"
    );
    assert!(
        (send.size.width.0 - 34.0).abs() <= 1.0 && (send.size.height.0 - 34.0).abs() <= 1.0,
        "send button should be a compact icon button: {send:?}"
    );

    // The send button is icon-only while keeping its accessible name.
    assert!(
        app.screen().texts().iter().all(|text| *text != "Send"),
        "send button should not render text: {:?}",
        app.screen().texts()
    );
    let send_node = app
        .screen()
        .accessibility(Some("id:composer-send"))
        .unwrap()
        .expect("send button in accessibility tree");
    assert_eq!(send_node.name, "Send");
}

#[test]
fn composer_mention_menu_inserts_workspace_path() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project, log) = start_app("mention");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(project.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(project.join("README.md"), "# Demo\n").unwrap();

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    app.type_text(input_selector(), "look at @main").unwrap();
    app.wait_for("trigger-option-0").ok();
    // The custom menu rows render as pressable views; select the first match.
    app.press("id:trigger-option-0").unwrap();
    app.wait_for("look at @src/main.rs").ok();
    app.submit(input_selector()).unwrap();
    app.wait_for("Received: look at @src/main.rs").unwrap();

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("@src/main.rs"),
        "prompt should include mentioned path: {logged}"
    );
}

#[test]
fn composer_attachments_send_paths_and_images() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project, log) = start_app("attach");
    let notes = project.join("notes.txt");
    let image = project.join("shot.png");
    std::fs::write(&notes, "remember the milk\n").unwrap();
    // 1x1 transparent PNG.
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
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    app.on_pick_paths(vec![notes.clone(), image.clone()])
        .unwrap();
    app.press("id:composer-attach").unwrap();
    app.wait_for("notes.txt").unwrap();
    app.wait_for("shot.png").unwrap();

    app.type_text(input_selector(), "check these").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Received: check these").unwrap();

    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("@notes.txt"),
        "file path attached: {logged}"
    );
    assert!(
        logged.contains("\"type\": \"image\"") && logged.contains("\"media_type\": \"image/png\""),
        "image content block sent: {logged}"
    );
}

#[test]
fn images_open_in_full_window_viewer() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project, _log) = start_app("image-viewer");
    let image = project.join("shot.png");
    // 1x1 transparent PNG.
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
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // A composer thumbnail opens the full-window viewer before sending.
    app.on_pick_paths(vec![image]).unwrap();
    app.press("id:composer-attach").unwrap();
    app.wait_for("label:Preview image shot.png").unwrap();
    app.press("label:Preview image shot.png").unwrap();
    app.wait_for("id:image-viewer").unwrap();
    // Escape dismisses the viewer.
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:image-viewer", std::time::Duration::from_secs(5))
        .unwrap();

    // The sent user bubble keeps a clickable thumbnail.
    app.type_text(input_selector(), "please show a screenshot")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Here is the screenshot.").unwrap();
    app.wait_for("label:View image shot.png").unwrap();
    app.press("label:View image shot.png").unwrap();
    app.wait_for("id:image-viewer").unwrap();
    app.wait_for("100%").unwrap();
    app.press("id:image-viewer-zoom-in").unwrap();
    app.wait_for("120%").unwrap();
    app.press("id:image-viewer-zoom-reset").unwrap();
    app.wait_for("100%").unwrap();
    // A press on the backdrop (outside the image) closes it too.
    app.press_at("id:image-viewer-backdrop", point(px(12.0), px(12.0)))
        .unwrap();
    app.wait_for_gone("id:image-viewer", std::time::Duration::from_secs(5))
        .unwrap();

    // Tool-returned images render in the tool card and share the viewer.
    app.wait_for("label:View tool image").unwrap();
    app.press("label:View tool image").unwrap();
    app.wait_for("id:image-viewer").unwrap();
    app.press("id:image-viewer-close").unwrap();
    app.wait_for_gone("id:image-viewer", std::time::Duration::from_secs(5))
        .unwrap();

    // A workspace-relative Markdown image resolves against the session cwd
    // and opens in the same viewer when pressed.
    app.type_text(input_selector(), "please draw a diagram")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Here is the diagram:").unwrap();
    app.wait_for("id:markdown-image").unwrap();
    app.press("id:markdown-image").unwrap();
    app.wait_for("id:image-viewer").unwrap();
    app.press("id:image-viewer-close").unwrap();
    app.wait_for_gone("id:image-viewer", std::time::Duration::from_secs(5))
        .unwrap();
}

#[test]
fn composer_provider_slash_commands_come_from_claude_init() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("slash-provider");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // First turn starts the process; init advertises the `review` command.
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for("Idle · $0.001").unwrap();

    app.type_text(input_selector(), "/rev").unwrap();
    app.wait_for("trigger-option-0").ok();
    app.press("id:trigger-option-0").unwrap();
    app.wait_for("/review").ok();
    app.submit(input_selector()).unwrap();
    app.wait_for("Received: /review").unwrap();
}

#[test]
fn composer_combines_agent_model_and_thinking_into_one_picker() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("combined-config");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    app.wait_for("id:session-config-picker").unwrap();
    app.wait_for_gone("id:agent-select", std::time::Duration::from_secs(2))
        .unwrap();
    app.wait_for_gone("id:model-select", std::time::Duration::from_secs(2))
        .unwrap();
    app.wait_for_gone("id:effort-select", std::time::Duration::from_secs(2))
        .unwrap();

    // One popover holds agent, model and thinking sections together.
    app.press("id:session-config-picker").unwrap();
    app.wait_for("id:session-config-panel").unwrap();
    app.wait_for("id:agent-section").unwrap();
    app.wait_for("id:agent-option-pi").unwrap();
    app.wait_for("id:model-option-sonnet").unwrap();
    app.wait_for("id:effort-option-high").unwrap();

    app.press("id:agent-option-pi").unwrap();
    app.wait_for_gone("id:session-config-panel", std::time::Duration::from_secs(2))
        .unwrap();

    app.press("id:session-config-picker").unwrap();
    app.wait_for("id:model-option-fake/fake-pi-two").unwrap();
    app.press("id:model-option-fake/fake-pi-two").unwrap();
    app.wait_for("Fake Pi Two · Medium ▾").unwrap();

    app.press("id:session-config-picker").unwrap();
    app.wait_for("id:effort-option-high").unwrap();
    app.press("id:effort-option-high").unwrap();
    app.wait_for("Fake Pi Two · High ▾").unwrap();
    let node = app
        .screen()
        .accessibility(Some("id:session-config-picker"))
        .unwrap()
        .expect("combined picker trigger in accessibility tree");
    assert!(
        node.name.contains("Pi")
            && node.name.contains("Fake Pi Two")
            && node.name.contains("High"),
        "trigger accessible name should summarize the configuration: {}",
        node.name
    );

    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake pi.").unwrap();
    app.wait_for("Idle · $0.001").unwrap();

    // Once the session starts the agent section is hidden while model and
    // thinking remain available in the same picker.
    app.press("id:session-config-picker").unwrap();
    app.wait_for("id:session-config-panel").unwrap();
    app.wait_for("id:model-option-fake/fake-pi-two").unwrap();
    app.wait_for("id:effort-option-high").unwrap();
    app.wait_for_gone("id:agent-section", std::time::Duration::from_secs(2))
        .unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:session-config-panel", std::time::Duration::from_secs(2))
        .unwrap();
}

#[test]
fn composer_lists_workspace_skills_and_preserves_picked_local_names() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project, _log) = start_app("slash-skills");
    for (name, description) in [("deploy", "Deploy the app"), ("clear", "Clear a deploy cache")] {
        let dir = project.join(".claude/skills").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: {description}\n---\n"),
        )
        .unwrap();
    }

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    // A draft session has no provider process yet; workspace skills are still listed.
    app.type_text(input_selector(), "/dep").unwrap();
    app.wait_for("trigger-option-0").unwrap();
    app.wait_for("Skills").unwrap();
    app.press("id:trigger-option-0").unwrap();
    app.wait_for("/deploy").ok();
    app.submit(input_selector()).unwrap();
    app.wait_for("Received: /deploy").unwrap();

    // A picked skill named like a local command reaches the provider instead of
    // clearing the session locally.
    app.type_text(input_selector(), "/clear").unwrap();
    app.wait_for("trigger-option-1").unwrap();
    app.press("id:trigger-option-1").unwrap();
    app.wait_for("/clear").ok();
    app.submit(input_selector()).unwrap();
    app.wait_for("Received: /clear").unwrap();
}
