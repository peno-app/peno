//! OpenCode tool-name and input normalization shared by ACP frames and history.

use serde_json::{Value, json};

/// Map OpenCode's raw tool titles (`bash`, `read`, `task`, ...) to the
/// canonical names the timeline renders specially.
pub fn canonical_tool_name(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "bash" | "shell" => Some("Bash"),
        "read" => Some("Read"),
        "write" => Some("Write"),
        "edit" | "patch" | "apply_patch" | "multiedit" => Some("Edit"),
        "glob" => Some("Glob"),
        "grep" => Some("Grep"),
        "list" | "ls" => Some("ls"),
        "webfetch" | "web_fetch" => Some("WebFetch"),
        "task" => Some("Agent"),
        "skill" => Some("Skill"),
        "todowrite" | "todo_write" => Some("TodoWrite"),
        "todoread" | "todo_read" => Some("TodoRead"),
        "question" => Some("AskUserQuestion"),
        _ => None,
    }
}

/// OpenCode uses camelCase tool inputs; add the snake_case aliases the shared
/// timeline helpers read while keeping the original keys.
pub fn normalize_input(input: Value) -> Value {
    let Value::Object(mut map) = input else {
        return input;
    };
    for (from, to) in [
        ("filePath", "file_path"),
        ("oldString", "old_string"),
        ("newString", "new_string"),
        ("replaceAll", "replace_all"),
        ("workingDirectory", "cwd"),
        ("workdir", "cwd"),
    ] {
        if !map.contains_key(to)
            && let Some(value) = map.get(from).cloned()
        {
            map.insert(to.to_owned(), value);
        }
    }
    Value::Object(map)
}

/// Normalize an input once the canonical tool name is known: OpenCode 2.x file
/// tools report the target as `path`, which the shared summaries read as
/// `file_path`.
pub fn normalize_tool_input(name: &str, input: Value) -> Value {
    let input = normalize_input(input);
    if !matches!(name, "Read" | "Write" | "Edit") {
        return input;
    }
    let Value::Object(mut map) = input else {
        return input;
    };
    if !map.contains_key("file_path")
        && let Some(path) = map.get("path").cloned()
    {
        map.insert("file_path".to_owned(), path);
    }
    Value::Object(map)
}

/// Parse tool arguments from a provider-supplied JSON string or value.
pub fn parse_tool_arguments(arguments: Option<&Value>) -> Value {
    let parsed = match arguments {
        Some(Value::String(raw)) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                json!({})
            } else {
                serde_json::from_str::<Value>(trimmed).unwrap_or_else(|_| json!({ "input": trimmed }))
            }
        }
        Some(value) if value.is_null() => json!({}),
        Some(value) => value.clone(),
        None => json!({}),
    };
    if parsed.is_object() {
        parsed
    } else {
        json!({ "input": parsed })
    }
}

fn raw_input_of(tool_call: &Value) -> Value {
    let raw = tool_call.get("rawInput").cloned().unwrap_or(Value::Null);
    if raw.is_object() {
        normalize_input(raw)
    } else if raw.is_null() {
        json!({})
    } else {
        normalize_input(json!({ "input": raw }))
    }
}

pub fn is_empty_input(input: &Value) -> bool {
    input.is_null() || input.as_object().is_some_and(|map| map.is_empty())
}

fn resolved_tool_name(tool_call: &Value, input: &Value) -> String {
    let title = tool_call
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|title| !title.is_empty());
    if let Some(name) = title.and_then(canonical_tool_name) {
        return name.to_owned();
    }
    let kind = tool_call
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("");
    let by_kind = match kind {
        "execute" => Some("Bash"),
        "read" => Some("Read"),
        "search" => Some("Grep"),
        "fetch" => Some("WebFetch"),
        "edit" => {
            let editing = input
                .get("old_string")
                .is_some_and(|value| !value.is_null());
            Some(if editing { "Edit" } else { "Write" })
        }
        _ => None,
    };
    if let Some(name) = by_kind {
        return name.to_owned();
    }
    title
        .or_else(|| tool_call.get("name").and_then(Value::as_str))
        .unwrap_or("tool")
        .to_owned()
}

/// Name and input for one OpenCode ACP tool call or permission request.
pub fn tool_fields(tool_call: &Value) -> (String, Value) {
    let input = raw_input_of(tool_call);
    let name = resolved_tool_name(tool_call, &input);
    let input = normalize_tool_input(&name, input);
    (name, input)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonicalizes_opencode_2_tool_names_and_paths() {
        let (name, input) = tool_fields(&json!({
            "title": "shell",
            "kind": "execute",
            "rawInput": {"command": "echo hi", "cwd": "/tmp/project"}
        }));
        assert_eq!(name, "Bash");
        assert_eq!(input["command"], "echo hi");

        let (name, input) = tool_fields(&json!({
            "title": "write",
            "kind": "edit",
            "rawInput": {"path": "/tmp/project/note.txt", "content": "hi"}
        }));
        assert_eq!(name, "Write");
        assert_eq!(input["file_path"], "/tmp/project/note.txt");
        assert_eq!(input["path"], "/tmp/project/note.txt");

        let (name, input) = tool_fields(&json!({
            "title": "edit",
            "kind": "edit",
            "rawInput": {"filePath": "/tmp/a", "oldString": "a", "newString": "b"}
        }));
        assert_eq!(name, "Edit");
        assert_eq!(input["file_path"], "/tmp/a");
        assert_eq!(input["old_string"], "a");
        assert_eq!(input["new_string"], "b");
    }

    #[test]
    fn parses_tool_arguments_json() {
        assert_eq!(
            parse_tool_arguments(Some(&json!(r#"{"path":"a.txt"}"#))),
            json!({ "path": "a.txt" })
        );
        assert_eq!(
            parse_tool_arguments(Some(&json!("plain"))),
            json!({ "input": "plain" })
        );
        assert_eq!(parse_tool_arguments(Some(&Value::Null)), json!({}));
        assert_eq!(parse_tool_arguments(None), json!({}));
    }
}
