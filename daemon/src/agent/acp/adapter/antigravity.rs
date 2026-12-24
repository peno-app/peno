//! Antigravity provider quirks in ACP frames.

use super::super::parse::*;
use super::*;
use crate::agent::events::ModelInfo;
use serde_json::Value;

impl AcpAdapter {
    /// Provider-quirk tool extraction: Antigravity capitalizes raw command
    /// fields and uses the full command line as the title.
    pub(super) fn tool_fields_default(&self, tool_call: &Value) -> (String, Value) {
        if self.flavor == AcpFlavor::CommandCode {
            return super::command_code::tool_fields(tool_call);
        }
        let (mut name, input) = tool_name_and_input(tool_call);
        if self.flavor != AcpFlavor::Antigravity {
            return (name, input);
        }
        if tool_call.get("kind").and_then(Value::as_str) == Some("execute") {
            name = "execute".to_owned();
        }
        (name, antigravity_command_input(input))
    }

    /// Antigravity wraps command output as `combinedOutput` / `exitCode`.
    pub(super) fn normalized_update<'a>(&self, update: &'a Value) -> std::borrow::Cow<'a, Value> {
        use std::borrow::Cow;
        if self.flavor != AcpFlavor::Antigravity {
            return Cow::Borrowed(update);
        }
        let Some(raw) = update.get("rawOutput").and_then(Value::as_object) else {
            return Cow::Borrowed(update);
        };
        let stdout = raw
            .get("combinedOutput")
            .or_else(|| raw.get("combined_output"))
            .and_then(Value::as_str);
        let exit_code = raw
            .get("exitCode")
            .or_else(|| raw.get("exit_code"))
            .and_then(Value::as_i64);
        if stdout.is_none() && exit_code.is_none() {
            return Cow::Borrowed(update);
        }
        let mut text = stdout.unwrap_or_default().to_owned();
        if let Some(code) = exit_code
            && code != 0
        {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&format!("Exit Code: {code}"));
        }
        let mut clone = update.clone();
        if let Some(object) = clone.as_object_mut() {
            object.insert("rawOutput".to_owned(), Value::String(text));
        }
        Cow::Owned(clone)
    }
}

pub(super) fn is_antigravity_placeholder(model_id: &str) -> bool {
    model_id.trim().starts_with("MODEL_PLACEHOLDER_")
}

/// Real `agy acp` returns family models in `configOptions` beside a
/// `thought_level` option, while `models.availableModels` may list leveled
/// variants (`gemini-4-neon-high`). Prefer the config options so the picker
/// offers families and lets the thinking selector pick the level.
pub(super) fn antigravity_models_from_result(result: &Value) -> Vec<ModelInfo> {
    if let Some(options) = result.get("configOptions").and_then(Value::as_array) {
        let mut models = models_from_config_options(options);
        models.retain(|model| !is_antigravity_placeholder(&model.id));
        if !models.is_empty() {
            return models;
        }
    }
    models_from_result(result)
        .into_iter()
        .filter(|model| !is_antigravity_placeholder(&model.id))
        .collect()
}

pub(super) fn antigravity_command_input(input: Value) -> Value {
    let Some(map) = input.as_object() else {
        return input;
    };
    let text = |keys: &[&str]| {
        keys.iter()
            .find_map(|key| map.get(*key).and_then(Value::as_str))
            .map(str::to_owned)
    };
    let Some(command) = text(&["CommandLine", "command_line", "commandLine"]) else {
        return input;
    };
    let mut out = serde_json::Map::new();
    out.insert("command".to_owned(), Value::String(command));
    if let Some(cwd) = text(&[
        "Cwd",
        "WorkingDirectory",
        "working_dir",
        "workingDir",
        "cwd",
    ]) {
        out.insert("cwd".to_owned(), Value::String(cwd));
    }
    Value::Object(out)
}
