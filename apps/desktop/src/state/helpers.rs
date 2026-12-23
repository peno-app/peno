//! Small pure helpers shared across state modules.

use serde_json::Value;

/// Current Unix time in milliseconds.
pub(super) fn now_unix_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

pub(super) fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        let mut out: String = text.chars().take(max).collect();
        out.push('…');
        out
    }
}

/// One-line summary shown in the approval bar and tool cards.
pub fn permission_summary(tool_name: &str, input: &Value, description: Option<&str>) -> String {
    if let Some(text) = description.filter(|d| !d.is_empty()) {
        return truncate_chars(text, 120);
    }
    tool_input_summary(tool_name, input)
}

/// Use the same bounded action summary for desktop rows and phone snapshots.
/// Approval descriptions keep their own wording and fallback below.
pub(crate) fn tool_action_summary(name: &str, input: &Value) -> String {
    use chat_presentation::{ToolAction, tool_action};
    let keys: &[&str] = match tool_action(name) {
        ToolAction::Run => &["command", "cmd", "script"],
        ToolAction::Read | ToolAction::Write | ToolAction::Edit => &[
            "file_path", "path", "filePath", "file", "filename", "target_file", "target",
        ],
        ToolAction::Search => &["pattern", "query", "path", "url"],
        ToolAction::Fetch => &["url", "query"],
        ToolAction::Delegate => &["description", "prompt", "task"],
        ToolAction::Other => &[],
    };
    let raw = keys
        .iter()
        .find_map(|key| {
            let text = match input.get(*key)? {
                Value::String(text) => text.clone(),
                Value::Array(items) => items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" "),
                _ => return None,
            };
            (!text.trim().is_empty()).then_some(text)
        })
        .unwrap_or_else(|| tool_input_summary(name, input));
    match raw.trim() {
        "" | "{}" | "null" | "[]" => String::new(),
        text => truncate_chars(&text.split_whitespace().collect::<Vec<_>>().join(" "), 160),
    }
}

/// Pick the most informative field of a tool's input as a one-line summary.
pub fn tool_input_summary(tool_name: &str, input: &Value) -> String {
    let field = match tool_name {
        "Bash" | "BashOutput" => "command",
        "Read" | "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => "file_path",
        "Glob" => "pattern",
        "Grep" => "pattern",
        "WebFetch" => "url",
        "WebSearch" => "query",
        "Task" | "Agent" => "description",
        "Skill" => "skill",
        _ => "",
    };
    if !field.is_empty()
        && let Some(value) = input.get(field).and_then(Value::as_str) {
            return truncate_chars(value, 160);
        }
    let text = serde_json::to_string(input).unwrap_or_default();
    truncate_chars(&text, 160)
}
