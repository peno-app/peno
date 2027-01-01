//! Composer, attachments, timeline rendering and image viewer end-to-end tests.

use super::support::*;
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
    assert!(texts.contains(&"feat/composer"), "branch chip: {texts:?}");
    assert!(texts.contains(&"6%"), "context percent: {texts:?}");
}

#[test]
fn composer_controls_show_border_only_on_hover() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app_with_os(
        "composer-quiet-controls",
        Some(nsh_core::platform::Os::MacOs),
    );

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    let border_alpha = |app: &Headless, selector: &str| {
        app.screen()
            .view_style(selector)
            .unwrap_or_else(|error| panic!("style {selector}: {error}"))
            .unwrap_or_else(|| panic!("{selector} is laid out"))
            .border_colors[0]
            & 0xff
    };
    let selectors = [
        "id:composer-add",
        "id:permission-select",
        "id:session-config-picker",
    ];
    for selector in selectors {
        assert_eq!(
            border_alpha(&app, selector),
            0,
            "{selector} should have no visible border at rest"
        );
    }
    for selector in selectors {
        app.hover(selector).unwrap();
        app.wait_until(
            &format!("{selector} border revealed on hover"),
            std::time::Duration::from_secs(2),
            |screen| {
                screen
                    .view_style(selector)
                    .ok()
                    .flatten()
                    .is_some_and(|style| style.border_colors[0] & 0xff > 0)
            },
        )
        .unwrap();
    }
}

#[test]
fn composer_pickers_leave_room_for_descriptions_and_scrollbar() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) =
        start_app_with_os("picker-layout", Some(nsh_core::platform::Os::MacOs));
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    let bounds =
        |app: &Headless, selector: &str| app.screen().layout(selector).unwrap().unwrap().bounds;
    let trigger = bounds(&app, "id:permission-select");
    app.press("id:permission-select").unwrap();
    let option = "id:permission-option-full-access";
    app.wait_for(option).unwrap();
    let row = bounds(&app, option);
    assert!(
        row.size.width >= px(360.0),
        "narrow permission row: {row:?}"
    );
    assert!(trigger.size.width < row.size.width);
    app.press_key("escape").unwrap();
    app.wait_for_gone(option, std::time::Duration::from_secs(2))
        .unwrap();

    open_session_picker(&mut app);
    app.wait_for("id:model-option-sonnet").unwrap();
    let rail = bounds(&app, "id:agent-section");
    let icon = bounds(&app, "id:agent-option-claude");
    let title = bounds(&app, "id:session-config-agent-title");
    let section = bounds(&app, "id:model-section");
    let row = bounds(&app, "id:model-option-sonnet");
    assert_eq!(icon.size.width, icon.size.height);
    assert!(rail.size.width <= px(60.0) && rail.right() <= title.origin.x);
    assert!(title.bottom() <= section.origin.y && section.origin.x >= rail.right());
    assert!(row.size.width >= px(280.0) && row.size.height > px(0.0));
    assert!(section.right() - row.right() >= px(12.0));
    assert!(
        !app.screen()
            .matches("id:agent-section >> text:Claude Code")
            .unwrap()
    );
    let agent = app
        .screen()
        .accessibility(Some("id:agent-option-claude"))
        .unwrap()
        .unwrap();
    assert_eq!(agent.name, "Claude Code");
    assert!(agent.selected);
    app.scroll("id:agent-section", rail.size.height).unwrap();
    assert_eq!(bounds(&app, "id:model-option-sonnet"), row);
    assert_eq!(bounds(&app, "id:session-config-agent-title"), title);
}

#[test]
fn branch_chip_has_no_background_on_hover() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project, _log) =
        start_app_with_os("branch-chip-hover", Some(nsh_core::platform::Os::MacOs));

    std::fs::create_dir_all(project.join(".git")).unwrap();
    std::fs::write(project.join(".git/HEAD"), "ref: refs/heads/feat/composer\n").unwrap();

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for("feat/composer").unwrap();

    let background = |app: &Headless| {
        app.screen()
            .view_style("id:composer-git-branch")
            .unwrap()
            .expect("branch chip is laid out")
            .background_color
    };
    assert_eq!(
        background(&app),
        None,
        "branch chip has no background at rest"
    );
    app.hover("id:composer-git-branch").unwrap();
    app.wait(std::time::Duration::from_millis(100)).unwrap();
    assert_eq!(
        background(&app),
        None,
        "branch chip has no background on hover"
    );
}

#[test]
fn composer_shows_workspace_name_left_of_branch() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project, _log) = start_app("composer-workspace");
    let folder = project.file_name().unwrap().to_string_lossy().into_owned();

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
        "12.5K / 200K tokens",
        "Used",
        "12.5K tokens",
        "Window",
        "200K tokens",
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
        "12K",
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
    assert!(texts.contains(&"Copy"), "code block copy button: {texts:?}");
}

#[test]
fn token_speed_is_shown_for_completed_turns() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) =
        start_app_with_os("token-speed", Some(nsh_core::platform::Os::MacOs));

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
        texts.iter().any(|t| t.contains("Output 500 tokens")),
        "turn output token count: {texts:?}"
    );
    assert!(texts.contains(&"2000 tok/s"), "speed chip: {texts:?}");

    // Turn usage lives on the reply footer row beside Copy, not on a separate line.
    let copy_bounds = app
        .screen()
        .layout("label:Copy reply")
        .unwrap()
        .expect("reply copy action is laid out")
        .bounds;
    let stats_bounds = app
        .screen()
        .layout("id:message-stats-2")
        .unwrap()
        .expect("turn stats are laid out in the reply footer")
        .bounds;
    let copy_center_y = copy_bounds.origin.y.0 + copy_bounds.size.height.0 / 2.0;
    let stats_center_y = stats_bounds.origin.y.0 + stats_bounds.size.height.0 / 2.0;
    assert!(
        (copy_center_y - stats_center_y).abs() <= 2.0,
        "stats should share the copy row: copy={copy_bounds:?} stats={stats_bounds:?}"
    );
    assert!(
        stats_bounds.origin.x.0 >= copy_bounds.origin.x.0 + copy_bounds.size.width.0,
        "stats should sit to the right of copy: copy={copy_bounds:?} stats={stats_bounds:?}"
    );
    let stats_opacity = |app: &nsh_testing::Headless| {
        app.screen()
            .view_style("id:message-stats-2")
            .unwrap()
            .unwrap_or_else(|| panic!("message-stats-2 is laid out"))
            .effective_opacity as f64
    };
    assert!(
        stats_opacity(&app) < 0.01,
        "completed replies keep their usage hidden until hovering"
    );
    app.hover("id:message-2").unwrap();
    app.wait_until(
        "stats revealed with the reply footer on hover",
        std::time::Duration::from_secs(2),
        |screen| {
            screen
                .view_style("id:message-stats-2")
                .ok()
                .flatten()
                .is_some_and(|style| style.effective_opacity >= 0.99)
        },
    )
    .unwrap();
}

#[test]
fn large_turn_output_tokens_are_compact_in_the_reply_footer() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("large-turn-tokens");
    // SAFETY: tests run serially (ENV_LOCK); no other thread reads the environment.
    unsafe {
        std::env::set_var("NSH_FAKE_CLAUDE_OUTPUT_TOKENS", "1183329");
    }

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();

    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for("Idle · $0.001").unwrap();
    app.wait_until(
        "compact output tokens in the reply footer",
        std::time::Duration::from_secs(5),
        |screen| {
            screen
                .texts()
                .iter()
                .any(|text| text.contains("Output 1.2M tokens"))
        },
    )
    .unwrap();
    let texts = app.screen().texts();
    assert!(
        !texts.iter().any(|text| text.contains("1183329")),
        "raw token count should not be shown in the footer: {texts:?}"
    );
}

#[test]
fn large_turn_output_tokens_show_exact_value_in_footer_tooltip() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) =
        start_app_with_os("large-turn-tooltip", Some(nsh_core::platform::Os::MacOs));
    // SAFETY: tests run serially (ENV_LOCK); no other thread reads the environment.
    unsafe {
        std::env::set_var("NSH_FAKE_CLAUDE_OUTPUT_TOKENS", "1183329");
    }

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();

    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for("Idle · $0.001").unwrap();
    app.hover("id:message-2").unwrap();
    app.wait_until(
        "turn stats revealed with the reply footer",
        std::time::Duration::from_secs(2),
        |screen| {
            screen
                .view_style("id:message-stats-2")
                .ok()
                .flatten()
                .is_some_and(|style| style.effective_opacity >= 0.99)
        },
    )
    .unwrap();
    app.hover("id:message-stats-2").unwrap();
    app.wait(std::time::Duration::from_millis(450)).unwrap();
    app.wait_for("id:message-stats-tooltip-2").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts
            .iter()
            .any(|text| text.contains("Output 1,183,329 tokens")),
        "tooltip should show the exact output token count: {texts:?}"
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
    let add = bounds(&app, "id:composer-add");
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
        (input.origin.y.0 - area.origin.y.0 - 18.0).abs() <= 1.5,
        "composer text should start 18pt below the input area: {area:?} {input:?}"
    );
    assert!(
        (input.origin.x.0 - card.origin.x.0 - 22.0).abs() <= 1.5,
        "composer text should sit 22pt from the card edge: {card:?} {input:?}"
    );
    assert!(
        area.size.height.0 >= input.size.height.0 + 37.0,
        "composer input area should include its vertical padding: {area:?} {input:?}"
    );

    // Dictation sits between the combined picker and the circular send button.
    assert!(add.origin.x.0 < picker.origin.x.0, "{add:?} {picker:?}");
    assert!(right(&picker) <= send.origin.x.0, "{picker:?} {send:?}");
    if let Some(voice) = app
        .screen()
        .layout("id:composer-voice")
        .unwrap()
        .filter(|v| !v.hidden)
    {
        let mic = voice.bounds;
        assert!(
            right(&picker) <= mic.origin.x.0 && right(&mic) <= send.origin.x.0,
            "voice should sit between model selection and send: {picker:?} {mic:?} {send:?}"
        );
        assert!(
            send.origin.x.0 - right(&mic) <= 10.0,
            "voice and send stay grouped"
        );
    } else {
        assert!(
            send.origin.x.0 - right(&picker) <= 10.0,
            "no empty microphone slot"
        );
    }
    assert!(
        (picker.size.height.0 - 32.0).abs() <= 2.0,
        "configuration picker should be a compact pill: {picker:?}"
    );
    assert!(
        (right(&send) - (card.origin.x.0 + card.size.width.0 - 15.0)).abs() <= 2.0,
        "send button should sit at the card's right edge: {card:?} {send:?}"
    );
    assert!(
        (send.size.width.0 - 40.0).abs() <= 1.0 && (send.size.height.0 - 40.0).abs() <= 1.0,
        "send button should occupy the circular 40pt transport slot: {send:?}"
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
fn composer_stop_button_matches_send_slot_as_icon_only() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) =
        start_app_with_os("composer-stop-icon", Some(nsh_core::platform::Os::MacOs));
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    // Set the fixture speed before the first message starts the persistent CLI.
    // SAFETY: tests run serially under ENV_LOCK.
    unsafe {
        std::env::set_var("NSH_FAKE_CLAUDE_SLOW", "0.25");
    }
    // V2 centers a fresh draft and docks the entire composer after the first
    // message. Compare Send and Stop in the same, docked conversation.
    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    app.wait_for("id:composer-send").unwrap();
    let send = app
        .screen()
        .layout("id:composer-send")
        .unwrap()
        .expect("send button laid out")
        .bounds;

    app.type_text(input_selector(), "slow hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("id:composer-stop").unwrap();
    app.wait_for_gone("id:composer-send", std::time::Duration::from_secs(2))
        .unwrap();

    let stop = app
        .screen()
        .layout("id:composer-stop")
        .unwrap()
        .expect("stop button laid out")
        .bounds;
    assert!(
        (stop.origin.x.0 - send.origin.x.0).abs() <= 1.0
            && (stop.origin.y.0 - send.origin.y.0).abs() <= 1.0,
        "stop should share the send slot without shifting: send {send:?} stop {stop:?}"
    );
    assert!(
        (stop.size.width.0 - send.size.width.0).abs() <= 1.0
            && (stop.size.height.0 - send.size.height.0).abs() <= 1.0,
        "stop should match the send icon button size: send {send:?} stop {stop:?}"
    );
    assert!(
        app.screen().texts().iter().all(|text| *text != "Stop"),
        "stop button should not render text: {:?}",
        app.screen().texts()
    );
    let stop_node = app
        .screen()
        .accessibility(Some("id:composer-stop"))
        .unwrap()
        .expect("stop button in accessibility tree");
    assert_eq!(stop_node.name, "Stop");

    app.hover("id:composer-stop").unwrap();
    app.wait(std::time::Duration::from_millis(450)).unwrap();
    app.wait_for("id:composer-stop-tooltip").unwrap();
    assert!(
        app.screen().texts().contains(&"Stop the current turn"),
        "stop tooltip missing: {:?}",
        app.screen().texts()
    );
    app.press("id:composer-stop").unwrap();
    app.wait_for("Stopped").unwrap();
    app.wait_for("id:composer-send").unwrap();
    // SAFETY: tests run serially (ENV_LOCK); no other thread reads the environment.
    unsafe {
        std::env::remove_var("NSH_FAKE_CLAUDE_SLOW");
    }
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

    app.on_open_dialog(vec![notes.clone(), image.clone()])
        .unwrap();
    app.press("id:composer-add").unwrap();
    app.wait_for("id:add-menu-files").unwrap();
    app.press("id:add-menu-files").unwrap();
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
    let (mut app, project, _log) =
        start_app_with_os("image-viewer", Some(nsh_core::platform::Os::MacOs));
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
    app.on_open_dialog(vec![image]).unwrap();
    app.press("id:composer-add").unwrap();
    app.wait_for("id:add-menu-files").unwrap();
    app.press("id:add-menu-files").unwrap();
    app.wait_for("label:Preview image shot.png").unwrap();
    app.press("label:Preview image shot.png").unwrap();
    app.wait_for("id:image-viewer").unwrap();
    // Escape dismisses the viewer.
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:image-viewer", std::time::Duration::from_secs(5))
        .unwrap();

    // Delay the tool result so the tool card is created before its image arrives.
    unsafe {
        std::env::set_var("NSH_FAKE_CLAUDE_TOOL_RESULT_DELAY", "0.5");
    }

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
    // The wheel zooms both ways, within 25%-800%.
    let picture = "id:image-viewer-picture";
    app.wheel(picture, point(px(0.0), px(-100.0))).unwrap();
    app.wait_for("272%").unwrap();
    app.wheel(picture, point(px(0.0), px(-5000.0))).unwrap();
    app.wait_for("800%").unwrap();
    app.wheel(picture, point(px(0.0), px(5000.0))).unwrap();
    app.wait_for("25%").unwrap();
    // A double press on the image restores 100%.
    app.press("id:image-viewer-zoom-reset").unwrap();
    app.press("id:image-viewer-zoom-in").unwrap();
    app.press(picture).unwrap();
    app.press(picture).unwrap();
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

    let bounds = |app: &Headless, selector: &str| {
        app.screen()
            .layout(selector)
            .unwrap_or_else(|error| panic!("layout {selector}: {error}"))
            .unwrap_or_else(|| panic!("{selector} is laid out"))
            .bounds
    };

    // Local commands and agent-reported commands are separate groups in both
    // the slash menu and the + Commands picker.
    app.type_text(input_selector(), "/").unwrap();
    app.wait_for("id:composer-trigger-menu").unwrap();
    app.wait_for("id:trigger-group-local").unwrap();
    app.wait_for("id:trigger-group-agent").unwrap();
    let local_group = bounds(&app, "id:trigger-group-local");
    let agent_group = bounds(&app, "id:trigger-group-agent");
    assert!(
        local_group.origin.y.0 + local_group.size.height.0 <= agent_group.origin.y.0 + 1.0,
        "local commands should sit above agent commands: {local_group:?} {agent_group:?}"
    );

    app.press_key("escape").unwrap();
    app.wait_for_gone(
        "id:composer-trigger-menu",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    app.press("id:composer-add").unwrap();
    app.wait_for("id:add-menu-commands").unwrap();
    app.press("id:add-menu-commands").unwrap();
    app.wait_for("id:add-menu-search").unwrap();
    app.wait_for("id:add-group-local").unwrap();
    app.wait_for("id:add-group-agent").unwrap();
    let local_group = bounds(&app, "id:add-group-local");
    let agent_group = bounds(&app, "id:add-group-agent");
    assert!(
        local_group.origin.y.0 + local_group.size.height.0 <= agent_group.origin.y.0 + 1.0,
        "local commands should sit above agent commands in the + picker: {local_group:?} {agent_group:?}"
    );
    app.type_text("id:add-menu-search", "review").unwrap();
    app.wait_for_gone("id:add-group-local", std::time::Duration::from_secs(2))
        .unwrap();
    app.press_key("escape").unwrap();
    app.wait_for("id:add-menu-files").unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:composer-add-panel", std::time::Duration::from_secs(2))
        .unwrap();

    // Complete the slash opened above with the provider command query.
    app.type_text(input_selector(), "rev").unwrap();
    app.wait_for("id:trigger-group-agent").unwrap();
    app.wait_for_gone("id:trigger-group-local", std::time::Duration::from_secs(2))
        .unwrap();
    app.wait_for("trigger-option-0").ok();
    app.press("id:trigger-option-0").unwrap();
    app.wait_for("/review").ok();
    app.submit(input_selector()).unwrap();
    app.wait_for("Received: /review").unwrap();
}

#[test]
fn composer_combines_agent_model_and_thinking_into_one_picker() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) =
        start_app_with_os("combined-config", Some(nsh_core::platform::Os::MacOs));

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

    // One popover holds agent and model rows; thinking levels live in each
    // model row's hover flyout.
    app.press("id:session-config-picker").unwrap();
    app.wait_for("id:session-config-panel").unwrap();
    app.wait_for("id:agent-section").unwrap();
    app.wait_for("id:agent-option-pi").unwrap();
    app.wait_for("id:model-option-sonnet").unwrap();
    app.press("id:model-effort-trigger-sonnet").unwrap();
    app.wait_for("id:model-effort-menu-sonnet").unwrap();
    app.wait_for("id:effort-option-high").unwrap();

    // Browsing Pi replaces only the model pane, not the session's agent.
    app.press("id:agent-option-pi").unwrap();
    app.wait_for("id:session-config-panel >> text:Pi").unwrap();
    app.wait_for("id:model-option-pi:fake/fake-pi-two").unwrap();
    app.wait_for_gone("id:model-option-sonnet", std::time::Duration::from_secs(2))
        .unwrap();
    app.wait_for_gone(
        "id:model-effort-menu-sonnet",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    wait_for_picker(&mut app, "Agent: Claude Code");
    choose_model_effort(&mut app, "pi:fake/fake-pi-two", "high");
    app.wait_for("Fake Pi Two · High").unwrap();

    let node = app
        .screen()
        .accessibility(Some("id:session-config-picker"))
        .unwrap()
        .expect("combined picker trigger in accessibility tree");
    assert!(
        node.name.contains("Pi") && node.name.contains("Fake Pi Two") && node.name.contains("High"),
        "trigger accessible name should summarize the configuration: {}",
        node.name
    );

    app.type_text(input_selector(), "hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Hello, I'm fake pi.").unwrap();
    app.wait_for("Idle · $0.001").unwrap();

    // Once the session starts the agent section is hidden while model and
    // thinking remain available in the same picker.
    open_session_picker(&mut app);
    app.wait_for("id:session-config-panel").unwrap();
    app.wait_for("id:model-option-fake/fake-pi-two").unwrap();
    open_model_effort_menu(&mut app, "fake/fake-pi-two");
    app.wait_for("id:effort-option-high").unwrap();
    app.wait_for_gone("id:agent-section", std::time::Duration::from_secs(2))
        .unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone(
        "id:model-effort-menu-fake/fake-pi-two",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:session-config-panel", std::time::Duration::from_secs(2))
        .unwrap();
}

#[test]
fn draft_agent_rail_is_keyboard_navigable_without_switching_the_session() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) =
        start_app_with_os("agent-rail-keys", Some(nsh_core::platform::Os::MacOs));
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    app.wait_for("id:model-option-sonnet").unwrap();
    // Search takes focus on open; the vertical toolbar is one Tab stop.
    app.press_key("tab").unwrap();
    app.press_key("down").unwrap();
    app.press_key("enter").unwrap();
    app.wait_for("id:model-option-pi:fake/fake-pi-two").unwrap();
    wait_for_picker(&mut app, "Agent: Claude Code");
    app.press_key("tab").unwrap();
    app.press_key("enter").unwrap();
    wait_for_picker(&mut app, "Agent: Pi");
    wait_for_picker(&mut app, "Model: Fake Pi One");
}

#[test]
fn draft_model_search_previews_cached_agents_and_commits_only_the_chosen_model() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("draft-model-search");
    app.set_viewport(Size::new(px(880.0), px(560.0))).unwrap();
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    wait_for_picker(&mut app, "Model: Sonnet");
    open_session_picker(&mut app);
    let panel = |app: &Headless| {
        app.screen()
            .layout("id:session-config-panel")
            .unwrap()
            .unwrap()
            .bounds
    };
    let original = panel(&app);
    assert!(
        original.origin.y >= px(0.0) && original.bottom() <= px(560.0),
        "{original:?}"
    );
    app.press("id:agent-option-pi").unwrap();
    app.wait_for("id:model-option-pi:fake/fake-pi-two").unwrap();
    assert_eq!(panel(&app), original);
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:session-config-panel", std::time::Duration::from_secs(2))
        .unwrap();
    wait_for_picker(&mut app, "Agent: Claude Code");
    wait_for_picker(&mut app, "Model: Sonnet");

    open_session_picker(&mut app);
    app.wait_for("id:model-option-sonnet").unwrap();
    let search = "id:session-config-search";
    app.type_text(search, "no-such-model").unwrap();
    app.wait_for("No matching agents or models").unwrap();
    assert_eq!(panel(&app), original);
    app.clear(search).unwrap();
    app.type_text(search, "FAKE-PI-TWO").unwrap();
    app.wait_for("id:model-option-pi:fake/fake-pi-two").unwrap();
    assert!(!app.screen().matches("id:agent-option-claude").unwrap());
    assert!(
        !app.screen()
            .matches("id:model-option-pi:fake/fake-pi-model")
            .unwrap()
    );
    assert!(
        !app.screen()
            .matches("id:session-config-use-default")
            .unwrap()
    );
    wait_for_picker(&mut app, "Agent: Claude Code");
    app.press("id:model-option-pi:fake/fake-pi-two").unwrap();
    wait_for_picker(&mut app, "Agent: Pi");
    wait_for_picker(&mut app, "Model: Fake Pi Two");
    open_session_picker(&mut app);
    app.wait_for("id:agent-option-claude").unwrap();
    app.wait_for("id:model-option-fake/fake-pi-model").unwrap();
    assert!(
        app.screen()
            .accessibility(Some("id:agent-option-pi"))
            .unwrap()
            .unwrap()
            .selected
    );
}

#[test]
fn model_effort_flyout_follows_hover_and_closes_after_leaving() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) =
        start_app_with_os("effort-hover", Some(nsh_core::platform::Os::MacOs));

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    app.wait_for("id:model-option-sonnet").unwrap();
    app.wait_for("id:model-option-haiku").unwrap();

    // Resting on a model row opens its thinking-level flyout; moving into the
    // flyout keeps it open past the close delay.
    app.hover("id:model-option-sonnet").unwrap();
    app.wait_for("id:model-effort-menu-sonnet").unwrap();
    app.wait_for("id:effort-option-default").unwrap();
    app.wait_for("id:effort-option-high").unwrap();
    app.hover("id:effort-option-high").unwrap();
    app.wait(std::time::Duration::from_millis(400)).unwrap();
    assert!(
        app.screen()
            .accessibility(Some("id:model-effort-menu-sonnet"))
            .unwrap()
            .is_some(),
        "moving the pointer into the flyout must keep it open"
    );

    // Moving to another row swaps the flyout.
    app.hover("id:model-option-haiku").unwrap();
    app.wait_for("id:model-effort-menu-haiku").unwrap();
    app.wait_for_gone(
        "id:model-effort-menu-sonnet",
        std::time::Duration::from_secs(2),
    )
    .unwrap();

    // Leaving both the row and its flyout closes it after the grace delay
    // without closing the surrounding model picker.
    app.hover(input_selector()).unwrap();
    app.wait(std::time::Duration::from_millis(400)).unwrap();
    app.wait_for_gone(
        "id:model-effort-menu-haiku",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    app.wait_for("id:session-config-panel").unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:session-config-panel", std::time::Duration::from_secs(2))
        .unwrap();
}

#[test]
fn model_effort_flyout_tracks_the_hovered_row_half_without_moving_the_trigger() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) =
        start_app_with_os("effort-sides", Some(nsh_core::platform::Os::MacOs));
    // Leave enough room for the native popup on either side of the picker.
    app.set_viewport(Size::new(px(1760.0), px(850.0))).unwrap();
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    app.wait_for("id:model-effort-trigger-sonnet").unwrap();
    let bounds =
        |app: &Headless, selector: &str| app.screen().layout(selector).unwrap().unwrap().bounds;
    let panel = bounds(&app, "id:session-config-panel");
    let menu = "id:model-effort-menu-sonnet";
    let name = "id:model-option-sonnet >> text:Sonnet";
    let trigger = "id:model-effort-trigger-sonnet";
    let trigger_bounds = bounds(&app, trigger);
    app.hover(name).unwrap();
    app.wait_for(menu).unwrap();
    assert_eq!(panel.origin.x - bounds(&app, menu).right(), px(6.0));
    assert_eq!(bounds(&app, trigger), trigger_bounds);
    app.hover(trigger).unwrap();
    assert_eq!(bounds(&app, menu).origin.x - panel.right(), px(6.0));
    assert_eq!(bounds(&app, trigger), trigger_bounds);
    app.hover(name).unwrap();
    assert!(bounds(&app, menu).right() < panel.origin.x);
    app.press(trigger).unwrap();
    assert!(bounds(&app, menu).origin.x > panel.right());
    assert_eq!(bounds(&app, "id:session-config-panel"), panel);
    app.hover("id:effort-option-high").unwrap();
    app.press("id:effort-option-high").unwrap();
    wait_for_picker(&mut app, "Thinking: High");
}

#[test]
fn model_effort_click_fallback_picks_model_and_level_together() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("effort-click");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    wait_for_picker(&mut app, "Model: Sonnet");
    open_session_picker(&mut app);
    app.wait_for("id:model-option-haiku").unwrap();

    // The trailing affordance opens the flyout without selecting the model.
    app.press("id:model-effort-trigger-haiku").unwrap();
    app.wait_for("id:model-effort-menu-haiku").unwrap();
    app.wait_for("id:effort-option-low").unwrap();
    app.wait_for("id:session-config-panel").unwrap();
    // At the default viewport the trailing button has no room on the right.
    // The native flip must clear the agent rail rather than covering its icons.
    let bounds = |selector: &str| app.screen().layout(selector).unwrap().unwrap().bounds;
    let menu = bounds("id:model-effort-menu-haiku");
    let panel = bounds("id:session-config-panel");
    assert!(menu.right() < panel.origin.x, "{menu:?} overlaps {panel:?}");
    wait_for_picker(&mut app, "Model: Sonnet");

    // Choosing a level applies model and effort in one step and closes picker.
    app.press("id:effort-option-low").unwrap();
    wait_for_picker(&mut app, "Model: Haiku");
    wait_for_picker(&mut app, "Thinking: Low");
    app.wait_for("Haiku · Low").unwrap();
    app.wait_for_gone("id:session-config-panel", std::time::Duration::from_secs(2))
        .unwrap();
}

#[test]
fn model_effort_levels_are_remembered_per_model_across_restarts() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let data_dir = temp_dir("effort-data");
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();
    let project = data_dir.join("project");
    std::fs::create_dir_all(&project).unwrap();
    let log1 = temp_log("effort-r1");
    let log2 = temp_log("effort-r2");
    let _ = std::fs::remove_file(&log1);
    let _ = std::fs::remove_file(&log2);
    // SAFETY: tests run serially (ENV_LOCK); no other thread reads the environment.
    unsafe {
        std::env::set_var("NSH_CLAUDE_BIN", fake_claude());
        std::env::remove_var("NSH_PENO_NO_STATE");
        std::env::set_var("NSH_FAKE_CLAUDE_LOG", &log1);
    }
    let start = |log: &std::path::Path| {
        unsafe {
            std::env::set_var("NSH_FAKE_CLAUDE_LOG", log);
        }
        let mut config = app_config();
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
        wait_for_picker(&mut app, "Agent: Claude Code");
        // Start the session so it is persisted rather than a draft.
        app.type_text(input_selector(), "hello").unwrap();
        app.submit(input_selector()).unwrap();
        app.wait_for("Hello, I'm fake claude.").unwrap();
        app.wait_for("Idle · $0.001").unwrap();

        open_session_picker(&mut app);
        choose_model_effort_by_click(&mut app, "sonnet", "high");
        wait_for_picker(&mut app, "Thinking: High");

        open_session_picker(&mut app);
        app.wait_for("id:model-option-haiku").unwrap();
        app.press("id:model-option-haiku").unwrap();
        wait_for_picker(&mut app, "Model: Haiku");
        wait_for_picker(&mut app, "Thinking: High");
        open_session_picker(&mut app);
        choose_model_effort_by_click(&mut app, "haiku", "low");
        wait_for_picker(&mut app, "Thinking: Low");

        // Switching back restores each model's own level.
        open_session_picker(&mut app);
        app.wait_for("id:model-option-sonnet").unwrap();
        app.press("id:model-option-sonnet").unwrap();
        wait_for_picker(&mut app, "Model: Sonnet");
        wait_for_picker(&mut app, "Thinking: High");
        open_session_picker(&mut app);
        app.wait_for("id:model-option-haiku").unwrap();
        app.press("id:model-option-haiku").unwrap();
        wait_for_picker(&mut app, "Model: Haiku");
        wait_for_picker(&mut app, "Thinking: Low");
    }
    let state = wait_for_state_text(&data_dir, "\"claude:haiku\": \"low\"");
    assert!(
        state.contains("\"claude:sonnet\": \"high\""),
        "sonnet effort should persist per model: {state}"
    );
    assert!(
        state.contains("\"claude:haiku\": \"low\""),
        "haiku effort should persist per model: {state}"
    );

    stop_daemon(&data_dir);
    {
        let mut app = start(&log2);
        app.wait_for("Hello").unwrap();
        wait_for_picker(&mut app, "Model: Haiku");
        wait_for_picker(&mut app, "Thinking: Low");
        open_session_picker(&mut app);
        app.wait_for("id:model-option-sonnet").unwrap();
        app.press("id:model-option-sonnet").unwrap();
        wait_for_picker(&mut app, "Model: Sonnet");
        wait_for_picker(&mut app, "Thinking: High");
        open_session_picker(&mut app);
        app.wait_for("id:model-option-haiku").unwrap();
        app.press("id:model-option-haiku").unwrap();
        wait_for_picker(&mut app, "Model: Haiku");
        wait_for_picker(&mut app, "Thinking: Low");
    }

    // A remembered level the model no longer offers falls back to Default
    // instead of being sent.
    stop_daemon(&data_dir);
    let state = wait_for_state_text(&data_dir, "\"claude:sonnet\": \"high\"");
    let invalid = state.replace(
        "\"claude:sonnet\": \"high\"",
        "\"claude:sonnet\": \"ultra\"",
    );
    assert_ne!(
        invalid, state,
        "state should contain the sonnet entry: {state}"
    );
    std::fs::write(data_dir.join("state.json"), invalid).unwrap();
    {
        let mut app = start(&log2);
        app.wait_for("Hello").unwrap();
        wait_for_picker(&mut app, "Model: Haiku");
        wait_for_picker(&mut app, "Thinking: Low");
        open_session_picker(&mut app);
        app.wait_for("id:model-option-sonnet").unwrap();
        assert!(
            app.screen()
                .texts()
                .iter()
                .all(|text| !text.eq_ignore_ascii_case("ultra")),
            "stale effort should not show on the sonnet row: {:?}",
            app.screen().texts()
        );
        app.press("id:model-option-sonnet").unwrap();
        wait_for_picker(&mut app, "Model: Sonnet");
        wait_for_picker(&mut app, "Thinking: Default");
    }
    stop_daemon(&data_dir);
    let _ = std::fs::remove_dir_all(&data_dir);
}

#[test]
fn model_effort_menu_probes_tracking_provider_levels_on_demand() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) = start_app("qoder-effort-probe");

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "qoder");
    wait_for_picker(&mut app, "Agent: Qoder");
    open_session_picker(&mut app);
    app.wait_for("id:model-option-fake-qoder-two").unwrap();
    app.wait_for("id:model-option-fake-qoder-one").unwrap();

    // The non-reasoning model has no cached choices; opening its flyout
    // triggers a one-off probe and drops the affordance once it reports none.
    app.wait_for("id:model-effort-trigger-fake-qoder-one")
        .unwrap();
    app.press("id:model-effort-trigger-fake-qoder-one").unwrap();
    app.wait_for_gone(
        "id:model-effort-trigger-fake-qoder-one",
        std::time::Duration::from_secs(5),
    )
    .unwrap();

    // The default reasoning model keeps its reported choices.
    app.wait_for("id:model-effort-trigger-fake-qoder-two")
        .unwrap();
    choose_model_effort_by_click(&mut app, "fake-qoder-two", "high");
    wait_for_picker(&mut app, "Thinking: High");
}

#[test]
fn composer_lists_workspace_skills_and_preserves_picked_local_names() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project, _log) = start_app("slash-skills");
    for (name, description) in [
        ("deploy", "Deploy the app"),
        ("clear", "Clear a deploy cache"),
        ("ship", "Ship a release"),
    ] {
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

    let wait_for_input = |app: &mut Headless, expected: &str| {
        let expected = expected.to_owned();
        app.wait_until(
            &format!("composer input `{expected}`"),
            std::time::Duration::from_secs(2),
            move |screen| {
                screen
                    .accessibility(Some(input_selector()))
                    .ok()
                    .flatten()
                    .and_then(|node| node.value)
                    .is_some_and(|value| value == expected)
            },
        )
        .unwrap();
    };

    // A draft session has no provider process yet; workspace skills are still listed.
    // Tab completes the highlighted skill without sending.
    app.type_text(input_selector(), "/dep").unwrap();
    app.wait_for("trigger-option-0").unwrap();
    app.wait_for("Skills").unwrap();
    app.press_key("tab").unwrap();
    wait_for_input(&mut app, "/deploy ");
    app.wait_for_gone(
        "id:composer-trigger-menu",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Received: /deploy").unwrap();

    // A picked skill named like a local command reaches the provider instead of
    // clearing the session locally.
    app.type_text(input_selector(), "/cl").unwrap();
    app.wait_for("trigger-option-1").unwrap();
    app.press_key("down").unwrap();
    app.press_key("tab").unwrap();
    wait_for_input(&mut app, "/clear ");
    app.wait_for_gone(
        "id:composer-trigger-menu",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Received: /clear").unwrap();

    // Pressing Enter on an exact skill token completes it into the draft first;
    // a second Enter sends it.
    app.type_text(input_selector(), "/ship").unwrap();
    app.wait_for("trigger-option-0").unwrap();
    app.press_key("enter").unwrap();
    wait_for_input(&mut app, "/ship ");
    app.wait_for_gone(
        "id:composer-trigger-menu",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Received: /ship").unwrap();
}

#[test]
fn composer_add_menu_picks_files_skills_and_commands() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project, _log) = start_app("add-menu");
    for (name, description) in [
        ("deploy", "Deploy the app"),
        ("clear", "Clear a deploy cache"),
    ] {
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

    let wait_for_input = |app: &mut Headless, expected: &str| {
        let expected = expected.to_owned();
        app.wait_until(
            &format!("composer input `{expected}`"),
            std::time::Duration::from_secs(2),
            move |screen| {
                screen
                    .accessibility(Some(input_selector()))
                    .ok()
                    .flatten()
                    .and_then(|node| node.value)
                    .is_some_and(|value| value == expected)
            },
        )
        .unwrap();
    };
    let wait_for_option = |app: &mut Headless, index: usize, needle: &str| {
        let selector = format!("id:add-option-{index}");
        let needle = needle.to_owned();
        app.wait_until(
            &format!("add menu option {index} containing `{needle}`"),
            std::time::Duration::from_secs(2),
            move |screen| {
                screen
                    .accessibility(Some(&selector))
                    .ok()
                    .flatten()
                    .is_some_and(|node| node.name.contains(&needle))
            },
        )
        .unwrap();
    };
    let wait_selected = |app: &mut Headless, selector: &'static str, want: bool| {
        app.wait_until(
            &format!("{selector} selected == {want}"),
            std::time::Duration::from_secs(2),
            move |screen| {
                screen
                    .accessibility(Some(selector))
                    .ok()
                    .flatten()
                    .is_some_and(|node| node.selected == want)
            },
        )
        .unwrap();
    };
    let open_page = |app: &mut Headless, row: &str| {
        app.press("id:composer-add").unwrap();
        app.wait_for(row).unwrap();
        app.press(row).unwrap();
        app.wait_for("id:add-menu-search").unwrap();
    };

    // The + menu groups attachments, skills and commands; the first row is
    // highlighted for keyboard use, and Escape goes back one page before
    // dismissing the popover.
    app.press("id:composer-add").unwrap();
    app.wait_for("id:add-menu-files").unwrap();
    app.wait_for("id:add-menu-skills").unwrap();
    app.wait_for("id:add-menu-commands").unwrap();
    wait_selected(&mut app, "id:add-menu-files", true);
    app.press_key("down").unwrap();
    wait_selected(&mut app, "id:add-menu-skills", true);
    app.press_key("enter").unwrap();
    app.wait_for("id:add-menu-search").unwrap();
    app.wait_for("add-option-0").unwrap();
    app.press_key("escape").unwrap();
    app.wait_for("id:add-menu-files").unwrap();
    wait_selected(&mut app, "id:add-menu-files", true);
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:composer-add-panel", std::time::Duration::from_secs(2))
        .unwrap();

    // A skill found through the description inserts its provider token into the
    // draft without sending.
    open_page(&mut app, "id:add-menu-skills");
    app.type_text("id:add-menu-search", "app").unwrap();
    wait_for_option(&mut app, 0, "/deploy");
    app.press_key("enter").unwrap();
    app.wait_for_gone("id:composer-add-panel", std::time::Duration::from_secs(2))
        .unwrap();
    wait_for_input(&mut app, "/deploy ");
    assert!(
        app.screen()
            .texts()
            .iter()
            .all(|text| !text.contains("Received: /deploy")),
        "picking a skill must not send the draft"
    );
    app.type_text(input_selector(), "run it").unwrap();
    wait_for_input(&mut app, "/deploy run it");
    app.submit(input_selector()).unwrap();
    app.wait_for("Received: /deploy run it").unwrap();

    // A picked skill named like a local command keeps its skill origin.
    open_page(&mut app, "id:add-menu-skills");
    app.type_text("id:add-menu-search", "clear").unwrap();
    wait_for_option(&mut app, 0, "/clear");
    app.press_key("enter").unwrap();
    wait_for_input(&mut app, "/clear ");
    app.submit(input_selector()).unwrap();
    app.wait_for("Received: /clear").unwrap();

    // Commands use the same picker, group local commands separately, insert
    // the token, and run on submit.
    open_page(&mut app, "id:add-menu-commands");
    app.wait_for("id:add-group-local").unwrap();
    app.type_text("id:add-menu-search", "help").unwrap();
    wait_for_option(&mut app, 0, "/help");
    app.press_key("tab").unwrap();
    wait_for_input(&mut app, "/help ");
    app.submit(input_selector()).unwrap();
    app.wait_for("text:/Available commands:/").unwrap();
}

#[test]
fn composer_add_menu_inserts_codex_skill_tokens() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project, _log) = start_app("add-codex-skill");
    let dir = project.join(".codex/skills/codex-ship");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("SKILL.md"),
        "---\nname: codex-ship\ndescription: Ship with Codex\n---\n",
    )
    .unwrap();

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    open_session_picker(&mut app);
    choose_agent_default(&mut app, "codex");
    wait_for_picker(&mut app, "Agent: Codex");

    app.press("id:composer-add").unwrap();
    app.wait_for("id:add-menu-skills").unwrap();
    app.press("id:add-menu-skills").unwrap();
    app.wait_for("id:add-menu-search").unwrap();
    app.wait_until(
        "add menu shows Codex skill",
        std::time::Duration::from_secs(2),
        |screen| {
            screen
                .accessibility(Some("id:add-option-0"))
                .ok()
                .flatten()
                .is_some_and(|node| node.name.contains("$codex-ship"))
        },
    )
    .unwrap();
    app.press_key("enter").unwrap();
    app.wait_until(
        "composer input takes `$codex-ship `",
        std::time::Duration::from_secs(2),
        |screen| {
            screen
                .accessibility(Some(input_selector()))
                .ok()
                .flatten()
                .and_then(|node| node.value)
                .is_some_and(|value| value == "$codex-ship ")
        },
    )
    .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Received: $codex-ship").unwrap();
}

#[test]
fn composer_slash_menu_floats_with_capped_height_and_reveals_selection() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project, _log) = start_app("slash-menu");
    for index in 0..12 {
        let name = format!("skill-{index:02}");
        let dir = project.join(".claude/skills").join(&name);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: Skill number {index}\n---\n"),
        )
        .unwrap();
    }

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    let bounds = |app: &Headless, selector: &str| {
        app.screen()
            .layout(selector)
            .unwrap_or_else(|error| panic!("layout {selector}: {error}"))
            .unwrap_or_else(|| panic!("{selector} is laid out"))
            .bounds
    };

    let card_before = bounds(&app, "id:composer-card");
    app.type_text(input_selector(), "/skill").unwrap();
    app.wait_for("trigger-option-0").unwrap();
    let card_after = bounds(&app, "id:composer-card");
    assert!(
        (card_after.size.height.0 - card_before.size.height.0).abs() <= 0.5
            && (card_after.origin.y.0 - card_before.origin.y.0).abs() <= 0.5,
        "slash menu should float without resizing the card: before {card_before:?}, after {card_after:?}"
    );

    let menu = bounds(&app, "id:composer-trigger-menu");
    assert!(
        menu.size.height.0 <= 244.0,
        "menu height should be capped: {menu:?}"
    );
    assert!(
        menu.origin.y.0 + menu.size.height.0 <= card_after.origin.y.0 + 1.0,
        "menu should sit above the composer card: {menu:?} {card_after:?}"
    );

    // Moving past the visible rows scrolls the highlighted row into view.
    for _ in 0..11 {
        app.press_key("down").unwrap();
    }
    let selected_11 = app
        .screen()
        .accessibility(Some("id:trigger-option-11"))
        .unwrap()
        .expect("option 11 in accessibility tree")
        .selected;
    assert!(selected_11, "ArrowDown should highlight option 11");
    let row = bounds(&app, "id:trigger-option-11");
    assert!(
        row.origin.y.0 >= menu.origin.y.0 - 1.0
            && row.origin.y.0 + row.size.height.0 <= menu.origin.y.0 + menu.size.height.0 + 1.0,
        "selected row should stay inside the menu viewport: row {row:?}, menu {menu:?}"
    );

    app.press_key("escape").unwrap();
    app.wait_for_gone(
        "id:composer-trigger-menu",
        std::time::Duration::from_secs(2),
    )
    .unwrap();
}

fn seed_fake_repo(project: &std::path::Path, current: &str, branches: &[&str], status: &str) {
    std::fs::create_dir_all(project.join(".git")).unwrap();
    std::fs::write(
        project.join(".git/HEAD"),
        format!("ref: refs/heads/{current}\n"),
    )
    .unwrap();
    std::fs::create_dir_all(project.join(".fake-git")).unwrap();
    std::fs::write(
        project.join(".fake-git/branches"),
        format!("{}\n", branches.join("\n")),
    )
    .unwrap();
    std::fs::write(project.join(".fake-git/status"), status).unwrap();
}

fn start_branch_app(
    tag: &str,
    current: &str,
    branches: &[&str],
    status: &str,
) -> (Headless, std::path::PathBuf) {
    let (mut app, project, _log) = start_app(tag);
    seed_fake_repo(&project, current, branches, status);
    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.wait_for("id:composer-git-branch").unwrap();
    (app, project)
}

fn open_branch_panel(app: &mut Headless) {
    app.press("id:composer-git-branch").unwrap();
    app.wait_for("id:branch-panel").unwrap();
}

fn head_branch(project: &std::path::Path) -> String {
    std::fs::read_to_string(project.join(".git/HEAD"))
        .unwrap()
        .trim()
        .strip_prefix("ref: refs/heads/")
        .unwrap()
        .to_owned()
}

fn wait_for_branch_chip(app: &mut Headless, branch: &str) {
    let branch = branch.to_owned();
    app.wait_until(
        &format!("branch chip shows {branch}"),
        std::time::Duration::from_secs(5),
        move |screen| {
            screen
                .accessibility(Some("id:composer-git-branch"))
                .ok()
                .flatten()
                .is_some_and(|node| node.name.contains(&branch))
        },
    )
    .unwrap();
}

#[test]
fn branch_picker_switches_copies_and_creates_branches() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project) = start_branch_app(
        "branch-picker",
        "feat/composer",
        &["feat/composer", "main", "release"],
        "",
    );

    open_branch_panel(&mut app);
    app.wait_for("id:branch-current").unwrap();
    app.wait_for("id:branch-option-0").unwrap();
    app.wait_for("id:branch-option-1").unwrap();
    let texts = app.screen().texts();
    assert!(texts.contains(&"feat/composer"), "current row: {texts:?}");
    assert!(texts.contains(&"main"), "local branch: {texts:?}");
    assert!(texts.contains(&"release"), "local branch: {texts:?}");
    assert!(
        app.screen().layout("id:branch-blocker").unwrap().is_none(),
        "clean checkout should not show a blocker"
    );

    // Arrow keys move the highlight and Enter activates it.
    app.press_key("down").unwrap();
    let second = app
        .screen()
        .accessibility(Some("id:branch-option-1"))
        .unwrap()
        .expect("second option in accessibility tree");
    assert!(second.selected, "ArrowDown should highlight option 1");
    app.press_key("enter").unwrap();
    app.wait_for_gone("id:branch-panel", std::time::Duration::from_secs(5))
        .unwrap();
    wait_for_branch_chip(&mut app, "release");
    assert_eq!(head_branch(&project), "release");

    // Copying from the current row keeps the old click-to-copy affordance;
    // Escape closes the popover.
    open_branch_panel(&mut app);
    app.wait_for("id:branch-option-0").unwrap();
    app.press("id:branch-copy").unwrap();
    assert_eq!(app.screen().clipboard(), Some("release"));
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:branch-panel", std::time::Duration::from_secs(5))
        .unwrap();

    // Clicking a filtered local branch switches branches.
    open_branch_panel(&mut app);
    app.type_text("id:branch-search", "main").unwrap();
    app.wait_for("id:branch-option-0").unwrap();
    app.press("id:branch-option-0").unwrap();
    app.wait_for_gone("id:branch-panel", std::time::Duration::from_secs(5))
        .unwrap();
    wait_for_branch_chip(&mut app, "main");
    assert_eq!(head_branch(&project), "main");

    // Submitting the search filter switches without a pointer press.
    open_branch_panel(&mut app);
    app.type_text("id:branch-search", "rel").unwrap();
    app.wait_for("id:branch-option-0").unwrap();
    app.submit("id:branch-search").unwrap();
    app.wait_for_gone("id:branch-panel", std::time::Duration::from_secs(5))
        .unwrap();
    wait_for_branch_chip(&mut app, "release");
    assert_eq!(head_branch(&project), "release");

    // An invalid query offers no create row.
    open_branch_panel(&mut app);
    app.type_text("id:branch-search", "bad name").unwrap();
    app.wait_for("id:branch-empty").unwrap();
    assert!(
        app.screen().layout("id:branch-create").unwrap().is_none(),
        "invalid branch names should not offer create"
    );
    app.clear("id:branch-search").unwrap();

    // A new valid name creates the branch from the current one.
    app.type_text("id:branch-search", "feature/new").unwrap();
    app.wait_for("id:branch-create").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts.contains(&"Create branch feature/new from release"),
        "create row label: {texts:?}"
    );
    app.press("id:branch-create").unwrap();
    app.wait_for_gone("id:branch-panel", std::time::Duration::from_secs(5))
        .unwrap();
    wait_for_branch_chip(&mut app, "feature/new");
    assert_eq!(head_branch(&project), "feature/new");
    let branches = std::fs::read_to_string(project.join(".fake-git/branches")).unwrap();
    assert!(
        branches.lines().any(|line| line == "feature/new"),
        "created branch recorded: {branches:?}"
    );
}

#[test]
fn branch_picker_blocks_dirty_worktree_and_in_progress_operations() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project) = start_branch_app(
        "branch-blocked",
        "main",
        &["main", "dev"],
        " M src/app.rs\n?? notes.txt\n",
    );

    open_branch_panel(&mut app);
    app.wait_for("id:branch-blocker").unwrap();
    app.wait_for("id:branch-option-0").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts.contains(&"Commit or discard 2 changed files before switching branches."),
        "dirty blocker: {texts:?}"
    );
    app.press("id:branch-option-0").unwrap();
    app.wait(std::time::Duration::from_millis(150)).unwrap();
    assert_eq!(head_branch(&project), "main");
    assert!(
        app.screen().layout("id:branch-panel").unwrap().is_some(),
        "panel stays open while blocked"
    );

    // Clearing the working tree and reopening lifts the blocker.
    std::fs::write(project.join(".fake-git/status"), "").unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:branch-panel", std::time::Duration::from_secs(5))
        .unwrap();
    open_branch_panel(&mut app);
    app.wait_for("id:branch-option-0").unwrap();
    assert!(
        app.screen().layout("id:branch-blocker").unwrap().is_none(),
        "blocker clears after status reload"
    );
    app.press("id:branch-option-0").unwrap();
    app.wait_for_gone("id:branch-panel", std::time::Duration::from_secs(5))
        .unwrap();
    wait_for_branch_chip(&mut app, "dev");
    assert_eq!(head_branch(&project), "dev");

    // An in-progress merge blocks switching too.
    std::fs::write(project.join(".git/MERGE_HEAD"), "0123456789abcdef\n").unwrap();
    open_branch_panel(&mut app);
    app.wait_for("id:branch-blocker").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts
            .iter()
            .any(|text| text.contains("merge") && text.contains("switching branches")),
        "merge blocker: {texts:?}"
    );
}

#[test]
fn branch_picker_reports_git_failure_and_keeps_checkout() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project) = start_branch_app("branch-fail", "main", &["main", "dev"], "");
    std::fs::write(
        project.join(".fake-git/fail"),
        "fatal: fake checkout failure\n",
    )
    .unwrap();

    open_branch_panel(&mut app);
    app.wait_for("id:branch-option-0").unwrap();
    app.press("id:branch-option-0").unwrap();
    app.wait_for("id:branch-error").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts.contains(&"Couldn't switch branches: fatal: fake checkout failure"),
        "switch error: {texts:?}"
    );
    assert_eq!(head_branch(&project), "main");
    assert!(
        app.screen().layout("id:branch-panel").unwrap().is_some(),
        "panel stays open on failure"
    );
}

#[test]
fn branch_picker_blocks_while_agent_is_running() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, project) = start_branch_app("branch-running", "main", &["main", "dev"], "");
    // SAFETY: tests run serially (ENV_LOCK); no other thread reads the environment.
    unsafe {
        std::env::set_var("NSH_FAKE_CLAUDE_SLOW", "0.25");
    }
    app.type_text(input_selector(), "slow hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("Stop").unwrap();

    open_branch_panel(&mut app);
    app.wait_for("id:branch-blocker").unwrap();
    let texts = app.screen().texts();
    assert!(
        texts.contains(&"Wait for the agent to finish."),
        "agent blocker: {texts:?}"
    );
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:branch-panel", std::time::Duration::from_secs(5))
        .unwrap();
    app.press("Stop").unwrap();
    app.wait_for("Stopped").unwrap();
    app.wait_for("Send").unwrap();
    // SAFETY: tests run serially (ENV_LOCK); no other thread reads the environment.
    unsafe {
        std::env::remove_var("NSH_FAKE_CLAUDE_SLOW");
    }

    // Once the turn settles the picker switches again.
    open_branch_panel(&mut app);
    app.wait_for("id:branch-option-0").unwrap();
    assert!(
        app.screen().layout("id:branch-blocker").unwrap().is_none(),
        "blocker clears after the turn stops: {:?}",
        app.screen().texts()
    );
    app.press("id:branch-option-0").unwrap();
    app.wait_for_gone("id:branch-panel", std::time::Duration::from_secs(5))
        .unwrap();
    wait_for_branch_chip(&mut app, "dev");
    assert_eq!(head_branch(&project), "dev");
}

#[test]
fn composer_queue_queues_removes_and_resumes_after_stop() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) =
        start_app_with_os("composer-queue", Some(nsh_core::platform::Os::MacOs));

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.type_text(input_selector(), "slow hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("id:composer-stop").unwrap();
    app.wait_for_gone("id:composer-send", std::time::Duration::from_secs(2))
        .unwrap();

    app.type_text(input_selector(), "queued to remove").unwrap();
    app.wait_for("id:composer-send").unwrap();
    app.wait_for_gone("id:composer-stop", std::time::Duration::from_secs(2))
        .unwrap();
    app.hover("id:composer-send").unwrap();
    app.wait(std::time::Duration::from_millis(450)).unwrap();
    app.wait_for("id:composer-send-tooltip").unwrap();
    assert!(
        app.screen()
            .texts()
            .contains(&"Queue for after the current turn"),
        "queue send tooltip missing: {:?}",
        app.screen().texts()
    );
    app.submit(input_selector()).unwrap();
    app.wait_for("id:composer-stop").unwrap();
    app.wait_for("id:composer-queue").unwrap();
    app.wait_for("Queued (1)").unwrap();
    app.press("id:composer-queue-remove-0").unwrap();
    app.wait_for_gone("id:composer-queue", std::time::Duration::from_secs(3))
        .unwrap();

    app.type_text(input_selector(), "queued after stop")
        .unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("id:composer-queue").unwrap();
    app.press("id:composer-stop").unwrap();
    app.wait_for("Queue paused after stopping").unwrap();
    assert_eq!(
        app.screen()
            .texts()
            .iter()
            .filter(|text| **text == "Queued (1)")
            .count(),
        1
    );
    app.press("id:composer-queue-resume").unwrap();
    app.wait_for("Received: queued after stop").unwrap();
    app.wait_for_gone("id:composer-queue", std::time::Duration::from_secs(3))
        .unwrap();
}

#[test]
fn composer_steer_setting_injects_into_running_turn() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, log) =
        start_app_with_os("composer-steer", Some(nsh_core::platform::Os::MacOs));

    app.wait_for("Open Folder").unwrap();
    app.press("id:settings-open").unwrap();
    app.wait_for("id:follow-up-steer").unwrap();
    app.press("id:follow-up-steer").unwrap();
    app.press_key("escape").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();

    app.type_text(input_selector(), "slow hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("id:composer-stop").unwrap();
    app.type_text(input_selector(), "steer now").unwrap();
    app.wait_until(
        "send button switches to Steer once the turn can accept steering",
        std::time::Duration::from_secs(3),
        |screen| {
            screen
                .accessibility(Some("id:composer-send"))
                .ok()
                .flatten()
                .is_some_and(|node| node.name == "Steer")
        },
    )
    .unwrap();
    app.hover("id:composer-send").unwrap();
    app.wait(std::time::Duration::from_millis(450)).unwrap();
    app.wait_for("id:composer-send-tooltip").unwrap();
    assert!(
        app.screen()
            .texts()
            .contains(&"Interrupt the current reply and steer"),
        "steer send tooltip missing: {:?}",
        app.screen().texts()
    );
    app.submit(input_selector()).unwrap();
    app.wait_for("steer now").unwrap();
    app.wait_for("Hello, I'm fake claude.").unwrap();
    assert!(!app.screen().texts().contains(&"Queued (1)"));
    let log_text = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        log_text.contains("priority_user") && log_text.contains("steer now"),
        "expected a priority user frame in the fake CLI log: {log_text}"
    );
}

#[test]
fn composer_queue_long_message_expands_and_edits() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _project, _log) =
        start_app_with_os("composer-queue-long", Some(nsh_core::platform::Os::MacOs));

    app.wait_for("Open Folder").unwrap();
    app.press("Open Folder").unwrap();
    app.wait_for("New Session").unwrap();
    app.type_text(input_selector(), "slow hello").unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("id:composer-stop").unwrap();

    let long_message = "queued detail ".repeat(12);
    app.type_text(input_selector(), &long_message).unwrap();
    app.submit(input_selector()).unwrap();
    app.wait_for("id:composer-queue").unwrap();
    app.wait_for("id:composer-queue-expand-0").unwrap();
    app.wait_for("Show more").unwrap();
    app.press("id:composer-queue-expand-0").unwrap();
    app.wait_for("Show less").unwrap();

    app.hover("id:composer-queue-item-0").unwrap();
    app.press("id:composer-queue-edit-0").unwrap();
    app.wait_for_gone("id:composer-queue", std::time::Duration::from_secs(3))
        .unwrap();
    app.wait_for("id:composer-send").unwrap();
}
