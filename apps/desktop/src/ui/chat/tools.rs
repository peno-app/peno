//! Tool call labels, status glyphs and expanded detail text.

use crate::agent::reducer::ToolStatus;

pub(crate) fn tool_row_label(name: &str, input: &serde_json::Value, status: ToolStatus) -> String {
    let action = crate::state::tool_action_text(name, input);
    // The local header can fall back to a JSON preview; never send it to the phone.
    let action = if action.is_empty() {
        crate::state::tool_input_summary(name, input).into()
    } else {
        action
    };
    crate::i18n::process_labels().tool(name, &action, status.into())
}

pub(crate) fn tool_kind_icon(name: &str) -> &'static str {
    use peno_chat_presentation::ToolAction;
    match peno_chat_presentation::tool_action(name) {
        ToolAction::Run => TOOL_RUN_ICON,
        ToolAction::Read | ToolAction::Write => TOOL_READ_ICON,
        ToolAction::Edit => TOOL_EDIT_ICON,
        ToolAction::Search | ToolAction::Fetch => TOOL_SEARCH_ICON,
        _ => TOOL_READ_ICON,
    }
}

pub(crate) fn tool_input_detail(input: &serde_json::Value) -> String {
    serde_json::to_string_pretty(input).unwrap_or_default()
}
const TOOL_SEARCH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>"#;
const TOOL_READ_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/></svg>"#;
const TOOL_EDIT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z"/><path d="m15 5 4 4"/></svg>"#;
const TOOL_RUN_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><polyline points="4 17 10 11 4 5"/><line x1="12" x2="20" y1="19" y2="19"/></svg>"#;

#[test]
fn only_the_tool_header_abbreviates_a_long_command() {
    let command = format!("echo {}\nprintf 'two  spaces'", "x".repeat(4_100));
    let input = serde_json::json!({"command": command});
    let header = tool_row_label("Bash", &input, ToolStatus::Done);
    assert!(header.ends_with('…'));
    let detail: serde_json::Value = serde_json::from_str(&tool_input_detail(&input)).unwrap();
    assert_eq!(detail, input);
}
