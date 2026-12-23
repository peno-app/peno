//! Command Code provider quirks in ACP frames.

use serde_json::{Value, json};

/// Command Code ACP tool calls carry no `name`; the title is
/// `"Label: detail"` (or a raw tool name for MCP/plugins) and `kind` is an
/// ACP category. Map known labels back to names the timeline understands.
fn title_label(title: &str) -> Option<(&str, &str)> {
    let (label, detail) = title.split_once(':')?;
    let label = label.trim();
    let detail = detail.trim();
    (!detail.is_empty()).then_some((label, detail))
}

fn canonical_tool_name(label: &str) -> Option<&'static str> {
    match label {
        "Read" => Some("Read"),
        "Write" => Some("Write"),
        "Edit" => Some("Edit"),
        "Shell" | "Command" | "Monitor" | "Kill" => Some("Bash"),
        "Search" => Some("Grep"),
        "Glob" => Some("Glob"),
        "List" => Some("ls"),
        "Fetch" => Some("WebFetch"),
        "Agent" => Some("Agent"),
        "Updating todos" => Some("TodoWrite"),
        "Diagnostics" => Some("Diagnostics"),
        _ => None,
    }
}

pub(super) fn is_question_tool_call(tool_call: &Value) -> bool {
    tool_call.get("kind").and_then(Value::as_str) == Some("other")
        && tool_call
            .pointer("/rawInput/question")
            .is_some_and(Value::is_string)
        && tool_call
            .pointer("/rawInput/options")
            .is_some_and(Value::is_array)
}

fn raw_input_of(tool_call: &Value) -> Value {
    let raw = tool_call.get("rawInput").cloned().unwrap_or(Value::Null);
    if raw.is_object() {
        raw
    } else if raw.is_null() {
        json!({})
    } else {
        json!({ "input": raw })
    }
}

pub(super) fn tool_fields(tool_call: &Value) -> (String, Value) {
    let input = raw_input_of(tool_call);
    if is_question_tool_call(tool_call) {
        return ("AskUserQuestion".to_owned(), input);
    }
    if let Some(title) = tool_call.get("title").and_then(Value::as_str) {
        if let Some((label, _)) = title_label(title)
            && let Some(name) = canonical_tool_name(label)
        {
            return (name.to_owned(), input);
        }
        let standalone = match title.trim() {
            "Updating todos" => Some("TodoWrite"),
            "Diagnostics" => Some("Diagnostics"),
            "ask_user_question" => Some("AskUserQuestion"),
            _ => None,
        };
        if let Some(name) = standalone {
            return (name.to_owned(), input);
        }
    }
    let kind = tool_call
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("");
    let by_kind = match kind {
        "read" => Some("Read"),
        "execute" => Some("Bash"),
        "search" => Some("Grep"),
        "fetch" => Some("WebFetch"),
        "edit" => {
            let editing = input.get("old_string").is_some()
                || input.get("oldString").is_some()
                || input.get("old_str").is_some();
            Some(if editing { "Edit" } else { "Write" })
        }
        _ => None,
    };
    if let Some(name) = by_kind {
        return (name.to_owned(), input);
    }
    let title = tool_call
        .get("title")
        .and_then(Value::as_str)
        .filter(|title| !title.is_empty());
    let name = title
        .or_else(|| tool_call.get("name").and_then(Value::as_str))
        .unwrap_or("tool")
        .to_owned();
    (name, input)
}
