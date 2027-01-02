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

/// Lucide icon data URI for a tool action, drawn in the surrounding text color.
pub(crate) fn tool_kind_icon(name: &str) -> &'static str {
    use nsh_icon_lucide::Lucide;
    use peno_chat_presentation::ToolAction;
    match peno_chat_presentation::tool_action(name) {
        ToolAction::Run => Lucide::Terminal.data_uri(),
        ToolAction::Read | ToolAction::Write => Lucide::FileText.data_uri(),
        ToolAction::Edit => Lucide::SquarePen.data_uri(),
        ToolAction::Search | ToolAction::Fetch => Lucide::Search.data_uri(),
        _ => Lucide::FileText.data_uri(),
    }
}

pub(crate) fn tool_has_input(input: &serde_json::Value) -> bool {
    match input {
        serde_json::Value::Null => false,
        serde_json::Value::Object(map) => !map.is_empty(),
        serde_json::Value::Array(items) => !items.is_empty(),
        serde_json::Value::String(text) => !text.trim().is_empty(),
        _ => true,
    }
}

pub(crate) fn tool_input_detail(input: &serde_json::Value) -> String {
    serde_json::to_string_pretty(input).unwrap_or_default()
}

#[test]
fn only_the_tool_header_abbreviates_a_long_command() {
    let command = format!("echo {}\nprintf 'two  spaces'", "x".repeat(4_100));
    let input = serde_json::json!({"command": command});
    let header = tool_row_label("Bash", &input, ToolStatus::Done);
    assert!(header.ends_with('…'));
    let detail: serde_json::Value = serde_json::from_str(&tool_input_detail(&input)).unwrap();
    assert_eq!(detail, input);
}
