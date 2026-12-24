//! fx tool-name and input normalization shared by ACP frames and history.

use serde_json::Value;

use crate::agent::opencode::tools;

pub use crate::agent::opencode::tools::parse_tool_arguments;

/// Map fx's snake_case tool names to the canonical names the timeline renders
/// specially.
pub fn canonical_tool_name(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "bash" | "shell" | "terminal" | "run_command" => Some("Bash"),
        "read" | "read_file" => Some("Read"),
        "write" | "write_file" => Some("Write"),
        "edit" | "edit_file" | "patch" | "apply_patch" | "multiedit" => Some("Edit"),
        "glob" | "glob_files" => Some("Glob"),
        "grep" | "grep_files" => Some("Grep"),
        "webfetch" | "web_fetch" => Some("WebFetch"),
        "websearch" | "web_search" => Some("WebSearch"),
        "skill" | "install_skill" => Some("Skill"),
        "task" | "agent" | "subagent" => Some("Agent"),
        _ => None,
    }
}

/// Normalize an fx tool call into the canonical name and the snake_case input
/// keys the shared timeline helpers read.
pub fn normalize_tool_fields(raw_name: &str, input: Value) -> (String, Value) {
    let name = canonical_tool_name(raw_name)
        .map(str::to_owned)
        .unwrap_or_else(|| raw_name.trim().to_owned());
    let input = tools::normalize_tool_input(&name, input);
    let input = match (name.as_str(), input) {
        ("Skill", Value::Object(mut map)) => {
            if !map.contains_key("skill") {
                for key in ["skill_name", "skillName", "name"] {
                    if let Some(value) = map.get(key).cloned() {
                        map.insert("skill".to_owned(), value);
                        break;
                    }
                }
            }
            Value::Object(map)
        }
        (_, input) => input,
    };
    (name, input)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn canonicalizes_fx_tool_names() {
        assert_eq!(canonical_tool_name("shell"), Some("Bash"));
        assert_eq!(canonical_tool_name("terminal"), Some("Bash"));
        assert_eq!(canonical_tool_name("read_file"), Some("Read"));
        assert_eq!(canonical_tool_name("write_file"), Some("Write"));
        assert_eq!(canonical_tool_name("edit_file"), Some("Edit"));
        assert_eq!(canonical_tool_name("glob_files"), Some("Glob"));
        assert_eq!(canonical_tool_name("grep_files"), Some("Grep"));
        assert_eq!(canonical_tool_name("web_fetch"), Some("WebFetch"));
        assert_eq!(canonical_tool_name("web_search"), Some("WebSearch"));
        assert_eq!(canonical_tool_name("install_skill"), Some("Skill"));
        assert_eq!(canonical_tool_name("subagent"), Some("Agent"));
        assert_eq!(canonical_tool_name("toolbox"), None);
    }

    #[test]
    fn normalizes_paths_and_skill_names() {
        let (name, input) = normalize_tool_fields(
            "write_file",
            json!({ "path": "/tmp/note.txt", "content": "hi" }),
        );
        assert_eq!(name, "Write");
        assert_eq!(input["file_path"], "/tmp/note.txt");
        assert_eq!(input["path"], "/tmp/note.txt");

        let (name, input) =
            normalize_tool_fields("install_skill", json!({ "name": "review" }));
        assert_eq!(name, "Skill");
        assert_eq!(input["skill"], "review");

        let (name, input) = normalize_tool_fields(
            "shell",
            json!({ "action": "run", "command": "echo hi" }),
        );
        assert_eq!(name, "Bash");
        assert_eq!(input["command"], "echo hi");
    }
}
