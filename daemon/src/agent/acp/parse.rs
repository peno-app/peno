//! ACP JSON parsing: content blocks, tools, models, effort config and usage.

use std::collections::HashSet;

use serde_json::Value;

use crate::agent::events::{AgentEvent, EffortOption, ModelInfo, ToolImage, Usage};

fn string_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

pub(super) fn block_text(content: Option<&Value>) -> Option<String> {
    match content {
        Some(Value::String(text)) => (!text.is_empty()).then(|| text.clone()),
        Some(Value::Array(blocks)) => {
            let parts: Vec<&str> = blocks
                .iter()
                .filter_map(|block| {
                    if block.get("type").and_then(Value::as_str) == Some("text") {
                        block.get("text").and_then(Value::as_str)
                    } else {
                        None
                    }
                })
                .filter(|text| !text.is_empty())
                .collect();
            (!parts.is_empty()).then(|| parts.join(""))
        }
        Some(Value::Object(map)) => {
            if map.get("type").and_then(Value::as_str) == Some("text") {
                map.get("text")
                    .and_then(Value::as_str)
                    .filter(|text| !text.is_empty())
                    .map(str::to_owned)
            } else {
                None
            }
        }
        _ => None,
    }
}

pub(super) fn tool_name_and_input(tool_call: &Value) -> (String, Value) {
    let raw_input = tool_call.get("rawInput").cloned().unwrap_or(Value::Null);
    let meta = tool_call.get("_meta");
    let meta_name = meta
        .and_then(|meta| meta.get("qoder"))
        .and_then(|qoder| qoder.get("toolName"))
        .or_else(|| meta.and_then(|meta| meta.get("codebuddy/toolName")))
        .or_else(|| meta.and_then(|meta| meta.get("codebuddy.ai/toolName")))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let wrapped_name = raw_input
        .get("toolName")
        .and_then(Value::as_str)
        .map(str::to_owned);
    if let Some(wrapped) = &wrapped_name
        && let Some(rest) = wrapped.strip_prefix("mcp__")
        && let Some(real) = rest.rsplit("__").next()
    {
        let input = raw_input
            .get("arguments")
            .cloned()
            .filter(Value::is_object)
            .unwrap_or_else(|| raw_input.clone());
        return (real.to_owned(), input);
    }
    let name = meta_name
        .or_else(|| wrapped_name.clone())
        .or_else(|| {
            tool_call
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .or_else(|| {
            tool_call
                .get("title")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .or_else(|| {
            tool_call
                .get("kind")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "tool".to_owned());
    let input = if raw_input.is_object() {
        raw_input
    } else if raw_input.is_null() {
        serde_json::json!({})
    } else {
        serde_json::json!({ "input": raw_input })
    };
    (name, input)
}

fn push_image(images: &mut Vec<ToolImage>, image: ToolImage) {
    if !images.contains(&image) {
        images.push(image);
    }
}

fn push_text(parts: &mut Vec<String>, images: &mut Vec<ToolImage>, text: String) {
    if text.is_empty() {
        return;
    }
    let (plain, embedded) = crate::agent::events::split_embedded_content(&text);
    if !plain.is_empty() {
        parts.push(plain);
    }
    for image in embedded {
        push_image(images, image);
    }
}

/// Tool result display text and inline images. Handles ACP content blocks as
/// well as embedded JSON array strings (CodeBuddy ViewImage) so base64 image
/// payloads are extracted as images instead of rendered as text.
pub(super) fn tool_result_parts(update: &Value) -> (String, Vec<ToolImage>) {
    let mut parts = Vec::new();
    let mut images = Vec::new();
    if let Some(items) = update.get("content").and_then(Value::as_array) {
        for item in items {
            if let Some(inner) = item.get("content") {
                match inner {
                    Value::Array(blocks) => {
                        for block in blocks {
                            if let Some(image) = crate::agent::events::tool_image_of(block) {
                                push_image(&mut images, image);
                            }
                        }
                    }
                    Value::Object(_) => {
                        if let Some(image) = crate::agent::events::tool_image_of(inner) {
                            push_image(&mut images, image);
                        }
                    }
                    _ => {}
                }
            }
            if let Some(image) = crate::agent::events::tool_image_of(item) {
                push_image(&mut images, image);
            }
            let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
            match kind {
                "content" => {
                    if let Some(text) = block_text(item.get("content")) {
                        push_text(&mut parts, &mut images, text);
                    } else if let Some(text) = item.get("content").and_then(Value::as_str) {
                        push_text(&mut parts, &mut images, text.to_owned());
                    }
                }
                "diff" => {
                    let path = item.get("path").and_then(Value::as_str).unwrap_or("");
                    let old = item.get("oldText").and_then(Value::as_str).unwrap_or("");
                    let new = item.get("newText").and_then(Value::as_str).unwrap_or("");
                    push_text(&mut parts, &mut images, format!("{path}\n-{old}\n+{new}"));
                }
                "terminal" => {
                    if let Some(text) = item.get("text").and_then(Value::as_str) {
                        push_text(&mut parts, &mut images, text.to_owned());
                    }
                }
                _ => {
                    if let Some(text) = item.get("text").and_then(Value::as_str) {
                        push_text(&mut parts, &mut images, text.to_owned());
                    }
                }
            }
        }
    }
    if parts.is_empty() {
        match update.get("rawOutput") {
            Some(Value::String(text)) => push_text(&mut parts, &mut images, text.clone()),
            Some(other) if !other.is_null() => {
                if let Some(text) = block_text(Some(other)) {
                    push_text(&mut parts, &mut images, text);
                } else {
                    push_text(&mut parts, &mut images, other.to_string());
                }
            }
            _ => {}
        }
    }
    if parts.is_empty()
        && let Some(text) = update.get("output").and_then(Value::as_str)
    {
        push_text(&mut parts, &mut images, text.to_owned());
    }
    (parts.join("\n"), images)
}

pub(super) fn is_auth_error(message: &str) -> bool {
    let lower = message.to_lowercase();
    lower.contains("authentication")
        || lower.contains("unauthorized")
        || lower.contains("login")
        || lower.contains("sign in")
        || lower.contains("401")
}

/// Per-model reasoning effort choices advertised in ACP model metadata
/// (CodeBuddy exposes them as `_meta.effortOptions`, alongside a default
/// pseudo-level that the live `thought_level` config option appends).
fn model_reasoning_efforts(item: &Value) -> Vec<EffortOption> {
    let Some(meta) = item.get("_meta") else {
        return Vec::new();
    };
    let Some(items) = meta.get("effortOptions").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut options = Vec::new();
    for option in items {
        let Some(id) = option.get("value").and_then(Value::as_str) else {
            continue;
        };
        if id.is_empty() {
            continue;
        }
        let label = option
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .unwrap_or(id);
        options.push(EffortOption {
            id: id.to_owned(),
            label: label.to_owned(),
        });
    }
    if !options.is_empty()
        && meta
            .get("supportsReasoning")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        && !options
            .iter()
            .any(|option| matches!(option.id.as_str(), "enabled" | "default"))
    {
        options.push(EffortOption {
            id: "enabled".to_owned(),
            label: "On (default)".to_owned(),
        });
    }
    options
}

pub(super) fn models_from_result(result: &Value) -> Vec<ModelInfo> {
    let config_current = result
        .get("configOptions")
        .and_then(Value::as_array)
        .and_then(|options| current_model_from_config(options));
    let state_current = result
        .pointer("/models/currentModelId")
        .and_then(Value::as_str)
        .or_else(|| result.get("currentModelId").and_then(Value::as_str))
        .map(str::to_owned);
    let current = config_current.or(state_current);
    if let Some(list) = result
        .pointer("/models/availableModels")
        .and_then(Value::as_array)
    {
        let models = models_from_available(list, current.as_deref());
        if !models.is_empty() {
            return models;
        }
    }
    result
        .get("configOptions")
        .and_then(Value::as_array)
        .map(|options| models_from_config_options(options))
        .unwrap_or_default()
}

pub(super) fn models_from_available(list: &[Value], current: Option<&str>) -> Vec<ModelInfo> {
    let mut seen = HashSet::new();
    let mut models = Vec::new();
    for item in list {
        let Some(id) = item.get("modelId").and_then(Value::as_str) else {
            continue;
        };
        if id.is_empty() || !seen.insert(id.to_owned()) {
            continue;
        }
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .unwrap_or(id);
        models.push(ModelInfo {
            id: id.to_owned(),
            provider: None,
            name: name.to_owned(),
            resolved: Some(id.to_owned()),
            context_window: item
                .get("contextWindow")
                .or_else(|| item.get("context_window"))
                .and_then(Value::as_u64)
                .filter(|window| *window > 0),
            credit_multiplier: model_credit_multiplier(item),
            reasoning_efforts: model_reasoning_efforts(item),
            default_effort: None,
            is_default: current == Some(id),
        });
    }
    models
}

pub(super) fn models_from_config_options(options: &[Value]) -> Vec<ModelInfo> {
    let Some(model_option) = options.iter().find(|option| {
        option.get("id").and_then(Value::as_str) == Some("model")
            || option.get("category").and_then(Value::as_str) == Some("model")
    }) else {
        return Vec::new();
    };
    let current = current_model_from_config(options);
    let mut models = Vec::new();
    let mut seen = HashSet::new();
    if let Some(items) = model_option.get("options").and_then(Value::as_array) {
        collect_config_models(items, current.as_deref(), &mut models, &mut seen);
    }
    models
}

fn collect_config_models(
    items: &[Value],
    current: Option<&str>,
    models: &mut Vec<ModelInfo>,
    seen: &mut HashSet<String>,
) {
    for option in items {
        if let Some(nested) = option.get("options").and_then(Value::as_array) {
            collect_config_models(nested, current, models, seen);
            continue;
        }
        let Some(id) = option.get("value").and_then(Value::as_str) else {
            continue;
        };
        if id.is_empty() || !seen.insert(id.to_owned()) {
            continue;
        }
        let name = option
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .unwrap_or(id);
        models.push(ModelInfo {
            id: id.to_owned(),
            provider: None,
            name: name.to_owned(),
            resolved: Some(id.to_owned()),
            context_window: option
                .get("contextWindow")
                .or_else(|| option.get("context_window"))
                .and_then(Value::as_u64)
                .filter(|window| *window > 0),
            credit_multiplier: model_credit_multiplier(option),
            reasoning_efforts: model_reasoning_efforts(option),
            default_effort: None,
            is_default: current == Some(id),
        });
    }
}

/// Credit multiplier advertised for an ACP model: CodeBuddy exposes it in
/// `_meta.credits` (`x0.29 credits`) and `description`; Qoder only in
/// `description` (`Vision · 0.30x Credit`).
pub(super) fn model_credit_multiplier(item: &Value) -> Option<String> {
    let meta_credits = item
        .get("_meta")
        .and_then(|meta| meta.get("credits"))
        .and_then(Value::as_str);
    let description = item.get("description").and_then(Value::as_str);
    [meta_credits, description]
        .into_iter()
        .flatten()
        .find_map(parse_credit_multiplier)
}

/// Extract a multiplier token such as `0.30x` or `x0.29` as `0.30x`/`0.29x`.
pub(super) fn parse_credit_multiplier(text: &str) -> Option<String> {
    for token in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.')) {
        let number = if let Some(number) =
            token.strip_suffix('x').or_else(|| token.strip_suffix('X'))
        {
            number
        } else if let Some(number) = token.strip_prefix('x').or_else(|| token.strip_prefix('X')) {
            number
        } else {
            continue;
        };
        let valid = number.starts_with(|c: char| c.is_ascii_digit())
            && number.chars().all(|c| c.is_ascii_digit() || c == '.')
            && number.parse::<f64>().is_ok();
        if valid {
            return Some(format!("{number}x"));
        }
    }
    None
}

/// A `thought_level` / `thinking` select option as a
/// `AgentEvent::ReasoningEffortsListed`; an empty option list clears the
/// current model's effort choices.
pub(super) fn effort_event_from_config(options: &[Value]) -> AgentEvent {
    let option = options.iter().find(|option| {
        option.get("category").and_then(Value::as_str) == Some("thought_level")
            || (option.get("category").and_then(Value::as_str) == Some("thinking")
                && option.get("type").and_then(Value::as_str) == Some("select"))
            || matches!(
                option.get("id").and_then(Value::as_str),
                Some("reasoning_effort")
                    | Some("thought_level")
                    | Some("thinking_level")
                    | Some("effortLevel")
                    | Some("effort")
            )
    });
    let config_id = option
        .and_then(|option| option.get("id"))
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    let choices: Vec<EffortOption> = option
        .and_then(|option| option.get("options"))
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let id = item.get("value").and_then(Value::as_str)?;
                    if id.is_empty() {
                        return None;
                    }
                    let label = item
                        .get("name")
                        .and_then(Value::as_str)
                        .filter(|name| !name.is_empty())
                        .unwrap_or(id);
                    Some(EffortOption {
                        id: id.to_owned(),
                        label: label.to_owned(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    if choices.is_empty() {
        return AgentEvent::ReasoningEffortsListed {
            config_id: None,
            options: Vec::new(),
            selected: None,
            allow_default: false,
        };
    }
    let selected = option
        .and_then(|option| option.get("currentValue"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    AgentEvent::ReasoningEffortsListed {
        config_id,
        options: choices,
        selected,
        allow_default: false,
    }
}

/// Raw permission-mode data reported by an ACP agent. The shared adapter maps
/// provider-native ids to neutral `PermissionMode`s using the provider dialect.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct RawPermissionModeOption {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct RawPermissionModes {
    pub config_id: Option<String>,
    pub modes: Vec<RawPermissionModeOption>,
    pub current: Option<String>,
}

fn parse_raw_mode_options(items: &[Value], value_key: &str) -> Vec<RawPermissionModeOption> {
    let mut modes = Vec::new();
    let mut seen = HashSet::new();
    for item in items {
        let Some(id) = item.get(value_key).and_then(Value::as_str) else {
            continue;
        };
        if id.is_empty() || !seen.insert(id.to_owned()) {
            continue;
        }
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .unwrap_or(id);
        modes.push(RawPermissionModeOption {
            id: id.to_owned(),
            name: name.to_owned(),
        });
    }
    modes
}

fn permission_modes_from_config_options(options: &[Value]) -> Option<RawPermissionModes> {
    let option = options.iter().find(|option| {
        option.get("category").and_then(Value::as_str) == Some("mode")
            || (option.get("id").and_then(Value::as_str) == Some("mode")
                && option.get("type").and_then(Value::as_str) == Some("select"))
    })?;
    let config_id = option
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    let modes = option
        .get("options")
        .and_then(Value::as_array)
        .map(|items| parse_raw_mode_options(items, "value"))
        .unwrap_or_default();
    let current = option
        .get("currentValue")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    Some(RawPermissionModes {
        config_id,
        modes,
        current,
    })
}

fn permission_modes_from_state(modes: &Value) -> Option<RawPermissionModes> {
    let available = modes.get("availableModes").and_then(Value::as_array)?;
    let options = parse_raw_mode_options(available, "id");
    let current = modes
        .get("currentModeId")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    Some(RawPermissionModes {
        config_id: None,
        modes: options,
        current,
    })
}

/// Permission modes reported in a `session/new` / `session/load` response,
/// merging `configOptions` (which also yields the config id) with `modes`.
pub(super) fn permission_modes_from_result(result: &Value) -> Option<RawPermissionModes> {
    let config = result
        .get("configOptions")
        .and_then(Value::as_array)
        .and_then(|options| permission_modes_from_config_options(options));
    let state = result.get("modes").and_then(permission_modes_from_state);
    match (config, state) {
        (Some(mut config), Some(state)) => {
            if config.modes.is_empty() {
                config.modes = state.modes;
            }
            if config.current.is_none() {
                config.current = state.current;
            }
            Some(config)
        }
        (Some(config), None) => Some(config),
        (None, Some(state)) => Some(state),
        (None, None) => None,
    }
}

/// Permission modes reported in an ACP `config_option_update` notification.
pub(super) fn permission_modes_from_config_update(options: &[Value]) -> Option<RawPermissionModes> {
    permission_modes_from_config_options(options)
}

pub(super) fn current_model_from_config(options: &[Value]) -> Option<String> {
    options
        .iter()
        .find(|option| {
            option.get("id").and_then(Value::as_str) == Some("model")
                || option.get("category").and_then(Value::as_str) == Some("model")
        })
        .and_then(|option| option.get("currentValue"))
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

pub(super) fn parse_usage(usage: Option<&Value>) -> Usage {
    let usage = usage.cloned().unwrap_or(Value::Null);
    let num = |key: &str| usage.get(key).and_then(Value::as_u64).unwrap_or(0);
    Usage {
        input_tokens: num("inputTokens"),
        output_tokens: num("outputTokens"),
        cache_read_input_tokens: num("cachedReadTokens"),
        cache_creation_input_tokens: num("cachedWriteTokens"),
    }
}

#[allow(dead_code)]
pub(super) fn _unused(value: &Value) -> Option<&str> {
    string_field(value, "id")
}
