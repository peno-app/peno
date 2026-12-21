//! ACP stdout frames -> provider-neutral [`AgentEvent`]s.

use std::collections::HashSet;

use serde_json::Value;

use super::protocol;
use crate::agent::events::{
    tool_images_of, AgentEvent, EffortOption, ModelInfo, PermissionOption, SlashCommand,
    ToolImage, TurnFinished, Usage,
};
use crate::agent::provider::SessionAdapter;
use crate::agent::reducer::NoticeTone;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcpFlavor {
    Qoder,
    CodeBuddy,
}

impl AcpFlavor {
    pub fn label(self) -> &'static str {
        match self {
            AcpFlavor::Qoder => "Qoder",
            AcpFlavor::CodeBuddy => "CodeBuddy",
        }
    }

    fn login_hint(self) -> &'static str {
        match self {
            AcpFlavor::Qoder => "Run `qodercli login` in your terminal first",
            AcpFlavor::CodeBuddy => "Run `codebuddy` in your terminal and sign in first",
        }
    }
}

/// Stateful decoder for one ACP session process.
#[derive(Debug)]
pub struct AcpAdapter {
    flavor: AcpFlavor,
    /// `session/load` replays old history as session updates; the app already
    /// paints history from the transcript, so those updates are ignored until
    /// the load response arrives.
    loading_history: bool,
    started_text: HashSet<String>,
    started_thinking: HashSet<String>,
    /// Incremented whenever a tool call or a new turn separates assistant text
    /// blocks, so a provider reusing (or omitting) `messageId` cannot merge a
    /// final reply into the preamble that appeared before the tools.
    block_epoch: u64,
}

impl AcpAdapter {
    pub fn new(flavor: AcpFlavor, resume: bool) -> Self {
        Self {
            flavor,
            loading_history: resume,
            started_text: HashSet::new(),
            started_thinking: HashSet::new(),
            block_epoch: 0,
        }
    }

    fn handle_update(&mut self, params: &Value) -> Vec<AgentEvent> {
        let Some(update) = params.get("update") else {
            return Vec::new();
        };
        let Some(kind) = update.get("sessionUpdate").and_then(Value::as_str) else {
            return Vec::new();
        };
        // Command catalogs are session metadata, not replayed history; keep
        // them even while session/load is replaying earlier transcript rows.
        if self.loading_history && kind != "available_commands_update" {
            return Vec::new();
        }
        match kind {
            "agent_message_chunk" => self.text_chunk(update, true),
            "agent_thought_chunk" => self.text_chunk(update, false),
            "tool_call" => {
                let Some(tool_use_id) = update
                    .get("toolCallId")
                    .and_then(Value::as_str)
                    .filter(|id| !id.is_empty())
                else {
                    return Vec::new();
                };
                let status = update.get("status").and_then(Value::as_str).unwrap_or("");
                let empty_input = update
                    .get("rawInput")
                    .map(|input| input.as_object().is_some_and(|map| map.is_empty()))
                    .unwrap_or(true);
                if status == "in_progress" && empty_input {
                    // CodeBuddy streams placeholder tool_call frames before the
                    // real pending/completed call with populated input.
                    return Vec::new();
                }
                let (name, input) = tool_name_and_input(update);
                self.block_epoch = self.block_epoch.wrapping_add(1);
                let mut events = vec![AgentEvent::ToolCall {
                    tool_use_id: tool_use_id.to_owned(),
                    name,
                    input,
                }];
                if status == "completed" || status == "failed" {
                    events.push(AgentEvent::ToolResult {
                        tool_use_id: tool_use_id.to_owned(),
                        content: content_text(update),
                        images: content_images(update),
                        is_error: status == "failed",
                    });
                }
                events
            }
            "tool_call_update" => {
                let Some(tool_use_id) = update
                    .get("toolCallId")
                    .and_then(Value::as_str)
                    .filter(|id| !id.is_empty())
                else {
                    return Vec::new();
                };
                let status = update.get("status").and_then(Value::as_str).unwrap_or("");
                if status == "completed" || status == "failed" {
                    self.block_epoch = self.block_epoch.wrapping_add(1);
                    vec![AgentEvent::ToolResult {
                        tool_use_id: tool_use_id.to_owned(),
                        content: content_text(update),
                        images: content_images(update),
                        is_error: status == "failed",
                    }]
                } else {
                    Vec::new()
                }
            }
            "available_commands_update" => {
                let commands = update
                    .get("availableCommands")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| {
                                let name = item.get("name").and_then(Value::as_str)?;
                                if name.is_empty() {
                                    return None;
                                }
                                let description = item
                                    .get("description")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_owned();
                                Some(SlashCommand {
                                    name: name.to_owned(),
                                    description,
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                vec![AgentEvent::SlashCommandsListed { commands }]
            }
            "config_option_update" => {
                let Some(options) = update.get("configOptions").and_then(Value::as_array) else {
                    return Vec::new();
                };
                let mut events = Vec::new();
                let models = models_from_config_options(options);
                if !models.is_empty() {
                    events.push(AgentEvent::ModelsListed { models });
                }
                events.push(effort_event_from_config(options));
                if let Some(model) = current_model_from_config(options) {
                    events.push(AgentEvent::SessionStarted {
                        session_id: None,
                        model: Some(model),
                        cwd: None,
                    });
                }
                events
            }
            _ => Vec::new(),
        }
    }

    fn text_chunk(&mut self, update: &Value, assistant: bool) -> Vec<AgentEvent> {
        let Some(text) = block_text(update.get("content")) else {
            return Vec::new();
        };
        let message_id = update
            .get("messageId")
            .and_then(Value::as_str)
            .or_else(|| {
                update
                    .pointer("/_meta/codebuddy.ai/messageId")
                    .and_then(Value::as_str)
            })
            .unwrap_or("default");
        let prefix = if assistant { "acp-text" } else { "acp-thought" };
        let key = format!("{prefix}:{message_id}:{}", self.block_epoch);
        let (started, start, delta) = if assistant {
            (
                &mut self.started_text,
                AgentEvent::TextStart { key: key.clone() },
                AgentEvent::TextDelta {
                    key: key.clone(),
                    text,
                },
            )
        } else {
            (
                &mut self.started_thinking,
                AgentEvent::ThinkingStart { key: key.clone() },
                AgentEvent::ThinkingDelta {
                    key: key.clone(),
                    text,
                },
            )
        };
        if started.insert(key) {
            vec![start, delta]
        } else {
            vec![delta]
        }
    }

    fn handle_permission_request(&mut self, value: &Value) -> Vec<AgentEvent> {
        let Some(raw_id) = value.get("id").cloned() else {
            return Vec::new();
        };
        let Some(params) = value.get("params") else {
            return Vec::new();
        };
        let request_id = match &raw_id {
            Value::String(id) => id.clone(),
            other => other.to_string(),
        };
        let options = params
            .get("options")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|option| {
                        let option_id = option.get("optionId").and_then(Value::as_str)?;
                        Some(PermissionOption {
                            option_id: option_id.to_owned(),
                            name: option
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or(option_id)
                                .to_owned(),
                            kind: option
                                .get("kind")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned(),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let tool_call = params.get("toolCall").cloned().unwrap_or(Value::Null);
        let (tool_name, input) = tool_name_and_input(&tool_call);
        let description = tool_call
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let tool_use_id = tool_call
            .get("toolCallId")
            .and_then(Value::as_str)
            .map(str::to_owned);
        self.block_epoch = self.block_epoch.wrapping_add(1);
        vec![AgentEvent::PermissionRequest {
            request_id,
            raw_id: Some(raw_id),
            tool_name,
            input,
            description,
            tool_use_id,
            options,
        }]
    }

    fn handle_response(&mut self, value: &Value) -> Vec<AgentEvent> {
        let id = value
            .get("id")
            .map(|id| match id {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .unwrap_or_default();
        if let Some(error) = value.get("error") {
            let message = error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("ACP request failed")
                .to_owned();
            let formatted = if is_auth_error(&message) {
                format!("{message}（{}）", self.flavor.login_hint())
            } else {
                message.clone()
            };
            if id.starts_with(protocol::SET_MODEL_ID_PREFIX)
                || id.starts_with(protocol::SET_MODE_ID_PREFIX)
                || id.starts_with(protocol::SET_CONFIG_ID_PREFIX)
            {
                return vec![AgentEvent::Notice {
                    text: format!("{}: {formatted}", self.flavor.label()),
                    tone: NoticeTone::Warning,
                }];
            }
            if id.starts_with(protocol::SESSION_NEW_ID)
                || id.starts_with(protocol::SESSION_LOAD_ID)
            {
                self.loading_history = false;
                let text = format!("{}: {formatted}", self.flavor.label());
                return vec![
                    AgentEvent::Notice {
                        text,
                        tone: NoticeTone::Error,
                    },
                    AgentEvent::TurnFinished(TurnFinished {
                        subtype: "error".to_owned(),
                        is_error: true,
                        result_text: String::new(),
                        session_id: None,
                        total_cost_usd: None,
                        num_turns: None,
                        duration_ms: None,
                        usage: Usage::default(),
                        context_window: None,
                    }),
                ];
            }
            if id.starts_with(protocol::PROMPT_ID_PREFIX) {
                self.started_text.clear();
                self.started_thinking.clear();
                self.block_epoch = self.block_epoch.wrapping_add(1);
                return vec![AgentEvent::TurnFinished(TurnFinished {
                    subtype: "error".to_owned(),
                    is_error: true,
                    result_text: formatted,
                    session_id: None,
                    total_cost_usd: None,
                    num_turns: None,
                    duration_ms: None,
                    usage: Usage::default(),
                    context_window: None,
                })];
            }
            if id == protocol::INIT_ID {
                return vec![AgentEvent::Notice {
                    text: format!("{}: {formatted}", self.flavor.label()),
                    tone: NoticeTone::Error,
                }];
            }
            return Vec::new();
        }
        let result = value.get("result").cloned().unwrap_or(Value::Null);
        if id == protocol::INIT_ID {
            return vec![AgentEvent::ProviderReady];
        }
        if id == protocol::SESSION_NEW_ID || id == protocol::SESSION_LOAD_ID {
            self.loading_history = false;
            let mut events = Vec::new();
            let session_id = result
                .get("sessionId")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let model = result
                .get("configOptions")
                .and_then(Value::as_array)
                .and_then(|options| current_model_from_config(options))
                .or_else(|| {
                    result
                        .get("currentModelId")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                });
            let models = models_from_result(&result);
            if !models.is_empty() {
                events.push(AgentEvent::ModelsListed { models });
            }
            if let Some(options) = result.get("configOptions").and_then(Value::as_array) {
                events.push(effort_event_from_config(options));
            }
            if session_id.is_some() || model.is_some() {
                events.push(AgentEvent::SessionStarted {
                    session_id,
                    model,
                    cwd: None,
                });
            }
            return events;
        }
        if id.starts_with(protocol::PROMPT_ID_PREFIX) {
            self.started_text.clear();
            self.started_thinking.clear();
            self.block_epoch = self.block_epoch.wrapping_add(1);
            let stop_reason = result
                .get("stopReason")
                .and_then(Value::as_str)
                .unwrap_or("end_turn");
            let cancelled = stop_reason == "cancelled";
            let usage = parse_usage(result.get("usage"));
            return vec![AgentEvent::TurnFinished(TurnFinished {
                subtype: if cancelled {
                    "error_during_execution".to_owned()
                } else {
                    stop_reason.to_owned()
                },
                is_error: cancelled,
                result_text: if cancelled {
                    "Stopped".to_owned()
                } else {
                    String::new()
                },
                session_id: None,
                total_cost_usd: None,
                num_turns: None,
                duration_ms: None,
                usage,
                context_window: None,
            })];
        }
        Vec::new()
    }
}

impl SessionAdapter for AcpAdapter {
    fn parse_line(&mut self, line: &str) -> Vec<AgentEvent> {
        let line = line.trim();
        if line.is_empty() {
            return Vec::new();
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            // Qoder prints plain-text cleanup lines when shutting down.
            return Vec::new();
        };
        if let Some(method) = value.get("method").and_then(Value::as_str) {
            return match method {
                "session/update" => self.handle_update(value.get("params").unwrap_or(&Value::Null)),
                "session/request_permission" => self.handle_permission_request(&value),
                _ => Vec::new(),
            };
        }
        if value.get("id").is_some() {
            return self.handle_response(&value);
        }
        Vec::new()
    }
}

fn string_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn block_text(content: Option<&Value>) -> Option<String> {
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

fn tool_name_and_input(tool_call: &Value) -> (String, Value) {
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
    if let Some(wrapped) = &wrapped_name {
        if let Some(rest) = wrapped.strip_prefix("mcp__") {
            if let Some(real) = rest.rsplit("__").next() {
                let input = raw_input
                    .get("arguments")
                    .cloned()
                    .filter(Value::is_object)
                    .unwrap_or_else(|| raw_input.clone());
                return (real.to_owned(), input);
            }
        }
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

/// Inline images returned in a tool call's content array.
fn content_images(update: &Value) -> Vec<ToolImage> {
    let Some(items) = update.get("content").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut images = Vec::new();
    for item in items {
        if let Some(inner) = item.get("content") {
            match inner {
                Value::Array(blocks) => images.extend(tool_images_of(blocks)),
                Value::Object(_) => images.extend(tool_images_of(std::slice::from_ref(inner))),
                _ => {}
            }
        }
        images.extend(tool_images_of(std::slice::from_ref(item)));
    }
    images
}

fn content_text(update: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(items) = update.get("content").and_then(Value::as_array) {
        for item in items {
            let kind = item.get("type").and_then(Value::as_str).unwrap_or("");
            match kind {
                "content" => {
                    if let Some(text) = block_text(item.get("content")) {
                        parts.push(text);
                    } else if let Some(text) = item.get("content").and_then(Value::as_str) {
                        parts.push(text.to_owned());
                    }
                }
                "diff" => {
                    let path = item.get("path").and_then(Value::as_str).unwrap_or("");
                    let old = item.get("oldText").and_then(Value::as_str).unwrap_or("");
                    let new = item.get("newText").and_then(Value::as_str).unwrap_or("");
                    parts.push(format!("{path}\n-{old}\n+{new}"));
                }
                "terminal" => {
                    if let Some(text) = item.get("text").and_then(Value::as_str) {
                        parts.push(text.to_owned());
                    }
                }
                _ => {
                    if let Some(text) = item.get("text").and_then(Value::as_str) {
                        parts.push(text.to_owned());
                    }
                }
            }
        }
    }
    if parts.is_empty() {
        match update.get("rawOutput") {
            Some(Value::String(text)) => parts.push(text.clone()),
            Some(other) if !other.is_null() => {
                if let Some(text) = block_text(Some(other)) {
                    parts.push(text);
                } else {
                    parts.push(other.to_string());
                }
            }
            _ => {}
        }
    }
    if parts.is_empty() {
        if let Some(text) = update.get("output").and_then(Value::as_str) {
            parts.push(text.to_owned());
        }
    }
    parts.join("\n")
}

fn is_auth_error(message: &str) -> bool {
    let lower = message.to_lowercase();
    lower.contains("authentication")
        || lower.contains("unauthorized")
        || lower.contains("login")
        || lower.contains("sign in")
        || lower.contains("401")
}

fn models_from_result(result: &Value) -> Vec<ModelInfo> {
    if let Some(list) = result
        .pointer("/models/availableModels")
        .and_then(Value::as_array)
    {
        let models = models_from_available(list);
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

fn models_from_available(list: &[Value]) -> Vec<ModelInfo> {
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
            reasoning_efforts: Vec::new(),
            default_effort: None,
        });
    }
    models
}

fn models_from_config_options(options: &[Value]) -> Vec<ModelInfo> {
    let Some(model_option) = options.iter().find(|option| {
        option.get("id").and_then(Value::as_str) == Some("model")
            || option.get("category").and_then(Value::as_str) == Some("model")
    }) else {
        return Vec::new();
    };
    let mut models = Vec::new();
    let mut seen = HashSet::new();
    for option in model_option
        .get("options")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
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
            reasoning_efforts: Vec::new(),
            default_effort: None,
        });
    }
    models
}

/// Credit multiplier advertised for an ACP model: CodeBuddy exposes it in
/// `_meta.credits` (`x0.29 credits`) and `description`; Qoder only in
/// `description` (`Vision · 0.30x Credit`).
fn model_credit_multiplier(item: &Value) -> Option<String> {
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
fn parse_credit_multiplier(text: &str) -> Option<String> {
    for token in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.')) {
        let number = if let Some(number) = token
            .strip_suffix('x')
            .or_else(|| token.strip_suffix('X'))
        {
            number
        } else if let Some(number) = token
            .strip_prefix('x')
            .or_else(|| token.strip_prefix('X'))
        {
            number
        } else {
            continue;
        };
        let valid = number.starts_with(|c: char| c.is_ascii_digit())
            && number
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.')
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
fn effort_event_from_config(options: &[Value]) -> AgentEvent {
    let option = options.iter().find(|option| {
        option.get("category").and_then(Value::as_str) == Some("thought_level")
            || (option.get("category").and_then(Value::as_str) == Some("thinking")
                && option.get("type").and_then(Value::as_str) == Some("select"))
            || matches!(
                option.get("id").and_then(Value::as_str),
                Some("reasoning_effort") | Some("thought_level")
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

fn current_model_from_config(options: &[Value]) -> Option<String> {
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

fn parse_usage(usage: Option<&Value>) -> Usage {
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
fn _unused(value: &Value) -> Option<&str> {
    string_field(value, "id")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_all(adapter: &mut AcpAdapter, lines: &[&str]) -> Vec<AgentEvent> {
        lines
            .iter()
            .flat_map(|line| adapter.parse_line(line))
            .collect()
    }

    #[test]
    fn tool_call_content_extracts_inline_images() {
        let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, false);
        let events = parse_all(
            &mut adapter,
            &[
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c1","status":"in_progress","title":"Read","kind":"read","rawInput":{"file_path":"shot.png"}}}}"#,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed","content":[{"type":"content","content":{"type":"text","text":"Image"}},{"type":"content","content":{"type":"image","mimeType":"image/png","data":"AAAA"}}]}}}"#,
            ],
        );
        assert!(
            events.iter().any(|event| matches!(
                event,
                AgentEvent::ToolResult { tool_use_id, content, images, .. }
                    if tool_use_id == "c1"
                        && content == "Image"
                        && images.len() == 1
                        && images[0].data == "AAAA"
            )),
            "{events:#?}"
        );
    }

    #[test]
    fn decodes_session_new_models_and_streams_text_and_tool() {
        let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, false);
        let events = parse_all(
            &mut adapter,
            &[
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"config_option_update","configOptions":[{"type":"select","id":"model","category":"model","currentValue":"fast","options":[{"value":"auto","name":"Auto"},{"value":"fast","name":"Fast"}]}]}}}"#,
                r#"{"jsonrpc":"2.0","id":"acp-session-new","result":{"sessionId":"sid-1","models":{"availableModels":[{"modelId":"auto","name":"Auto"},{"modelId":"fast","name":"Fast"}]},"configOptions":[{"id":"model","category":"model","currentValue":"fast","options":[{"value":"fast","name":"Fast"}]}]}}"#,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","messageId":"m1","content":{"type":"text","text":"Hel"}}}}"#,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","messageId":"m1","content":{"type":"text","text":"lo"}}}}"#,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c1","status":"pending","title":"echo hi","kind":"execute","rawInput":{"command":"echo hi"},"_meta":{"qoder":{"toolName":"Bash"}}}}}"#,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed","content":[{"type":"content","content":{"type":"text","text":"hi"}}]}}}"#,
                r#"{"jsonrpc":"2.0","id":"acp-prompt-1","result":{"stopReason":"end_turn","usage":{"inputTokens":5,"outputTokens":3}}}"#,
            ],
        );
        assert!(events.iter().any(|event| matches!(event, AgentEvent::SessionStarted { session_id: Some(id), .. } if id == "sid-1")), "{events:#?}");
        assert!(events.iter().any(
            |event| matches!(event, AgentEvent::ModelsListed { models } if models.len() == 2)
        ));
        assert!(
            events
                .iter()
                .any(|event| matches!(event, AgentEvent::TextDelta { text, .. } if text == "Hel"))
        );
        assert!(
            events
                .iter()
                .any(|event| matches!(event, AgentEvent::ToolCall { name, .. } if name == "Bash"))
        );
        assert!(events.iter().any(
            |event| matches!(event, AgentEvent::ToolResult { content, .. } if content == "hi")
        ));
        assert!(events.iter().any(|event| matches!(event, AgentEvent::TurnFinished(finished) if !finished.is_error && finished.usage.input_tokens == 5)));
    }

    #[test]
    fn thought_level_config_option_becomes_effort_state() {
        let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, false);
        let events = adapter.parse_line(
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"config_option_update","configOptions":[{"type":"select","id":"reasoning_effort","name":"Reasoning Effort","category":"thought_level","currentValue":"high","options":[{"value":"low","name":"Low"},{"value":"medium","name":"Medium"},{"value":"high","name":"High"}]}]}}}"#,
        );
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::ReasoningEffortsListed { config_id, options, selected, allow_default }
                if config_id.as_deref() == Some("reasoning_effort")
                    && options.len() == 3
                    && selected.as_deref() == Some("high")
                    && !allow_default
        )));
    }

    #[test]
    fn effort_config_id_follows_the_advertised_option() {
        let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, false);
        let events = adapter.parse_line(
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"config_option_update","configOptions":[{"type":"select","id":"effortLevel","name":"Effort","category":"thought_level","currentValue":"high","options":[{"value":"low","name":"Low"},{"value":"high","name":"High"}]}]}}}"#,
        );
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::ReasoningEffortsListed { config_id, options, selected, .. }
                if config_id.as_deref() == Some("effortLevel")
                    && options.len() == 2
                    && selected.as_deref() == Some("high")
        )));
    }

    #[test]
    fn missing_thought_level_option_clears_effort_choices() {
        let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, false);
        let events = adapter.parse_line(
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"config_option_update","configOptions":[{"type":"select","id":"mode","name":"Mode","category":"mode","currentValue":"default","options":[{"value":"default","name":"Default"}]}]}}}"#,
        );
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::ReasoningEffortsListed { config_id, options, selected, allow_default }
                if config_id.is_none()
                    && options.is_empty()
                    && selected.is_none()
                    && !allow_default
        )));
    }

    #[test]
    fn decodes_permission_request_options_and_legacy_kinds() {
        let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, false);
        let events = parse_all(
            &mut adapter,
            &[
                r#"{"jsonrpc":"2.0","id":7,"method":"session/request_permission","params":{"sessionId":"sid","options":[{"optionId":"proceed_once","name":"Allow","kind":"allow_once"},{"optionId":"cancel","name":"Reject","kind":"reject_once"}],"toolCall":{"toolCallId":"c1","title":"Write note.txt","kind":"edit","rawInput":{"file_path":"/tmp/note.txt","content":"x"},"_meta":{"qoder":{"toolName":"Write"}}}}}"#,
            ],
        );
        let Some(AgentEvent::PermissionRequest {
            raw_id,
            tool_name,
            options,
            tool_use_id,
            ..
        }) = events.first()
        else {
            panic!("expected permission request: {events:#?}");
        };
        assert_eq!(raw_id.as_ref(), Some(&serde_json::json!(7)));
        assert_eq!(tool_name, "Write");
        assert_eq!(tool_use_id.as_deref(), Some("c1"));
        assert_eq!(options.len(), 2);
        assert_eq!(options[0].option_id, "proceed_once");
    }

    #[test]
    fn ignores_qoder_cleanup_lines_and_replay_until_load_response() {
        let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, true);
        let events = parse_all(
            &mut adapter,
            &[
                "Received interrupt signal. Cleaning up resources...",
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"old"}}}}"#,
                r#"{"jsonrpc":"2.0","id":"acp-session-load","result":{"sessionId":"sid","models":{"availableModels":[{"modelId":"auto","name":"Auto"}]}}}"#,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"new"}}}}"#,
            ],
        );
        assert!(
            !events
                .iter()
                .any(|event| matches!(event, AgentEvent::TextDelta { text, .. } if text == "old"))
        );
        assert!(
            events
                .iter()
                .any(|event| matches!(event, AgentEvent::TextDelta { text, .. } if text == "new"))
        );
    }

    #[test]
    fn initialize_response_requests_session_open() {
        let mut adapter = AcpAdapter::new(AcpFlavor::CodeBuddy, false);
        let events = parse_all(
            &mut adapter,
            &[r#"{"jsonrpc":"2.0","id":"acp-init","result":{"protocolVersion":1}}"#],
        );
        assert!(matches!(events.as_slice(), [AgentEvent::ProviderReady]), "{events:#?}");
    }

    #[test]
    fn decodes_codebuddy_tool_names_and_raw_output() {
        let mut adapter = AcpAdapter::new(AcpFlavor::CodeBuddy, false);
        let events = parse_all(
            &mut adapter,
            &[
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c1","status":"in_progress","title":"Bash","kind":"other","input":{},"rawInput":{},"_meta":{"codebuddy.ai/toolName":"Bash"}}}}"#,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c1","status":"pending","title":"`echo hi`","kind":"execute","rawInput":{"command":"echo hi","description":"Echo hi"},"_meta":{"codebuddy.ai/toolName":"Bash"}}}}"#,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed","rawOutput":{"type":"text","text":"Stdout: hi\r\n\nExit Code: 0"}}}}"#,
            ],
        );
        let calls: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                AgentEvent::ToolCall { name, input, .. } => Some((name.clone(), input.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(calls.len(), 1, "{events:#?}");
        assert_eq!(calls[0].0, "Bash");
        assert_eq!(calls[0].1, serde_json::json!({"command":"echo hi","description":"Echo hi"}));
        assert!(events.iter().any(|event| matches!(event, AgentEvent::ToolResult { content, .. } if content.contains("Stdout: hi"))), "{events:#?}");
    }

    #[test]
    fn splits_assistant_text_around_tool_calls() {
        use crate::agent::reducer::{Item, replay};
        let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, false);
        let events = parse_all(
            &mut adapter,
            &[
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","messageId":"m1","content":{"type":"text","text":"before"}}}}"#,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c1","status":"pending","title":"Bash","kind":"execute","rawInput":{"command":"ls"},"_meta":{"qoder":{"toolName":"Bash"}}}}}"#,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed","content":[{"type":"content","content":{"type":"text","text":"ok"}}]}}}"#,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","messageId":"m1","content":{"type":"text","text":"after"}}}}"#,
            ],
        );
        let starts: Vec<&String> = events
            .iter()
            .filter_map(|event| match event {
                AgentEvent::TextStart { key } => Some(key),
                _ => None,
            })
            .collect();
        assert_eq!(starts.len(), 2, "{events:#?}");
        assert_ne!(starts[0], starts[1], "text blocks must not share a key");
        let (_, items) = replay(events);
        assert!(matches!(&items[0], Item::Assistant { text, .. } if text == "before"), "{items:#?}");
        assert!(matches!(&items[1], Item::Tool { .. }), "{items:#?}");
        assert!(matches!(&items[2], Item::Assistant { text, .. } if text == "after"), "{items:#?}");
    }

    #[test]
    fn restores_mcp_wrapped_tool_names() {
        let (name, input) = tool_name_and_input(&serde_json::json!({
            "rawInput": { "toolName": "mcp__docs__search", "arguments": { "q": "acp" } },
            "_meta": { "qoder": { "toolName": "mcp_call" } }
        }));
        assert_eq!(name, "search");
        assert_eq!(input, serde_json::json!({ "q": "acp" }));
    }

    #[test]
    fn extracts_credit_multipliers_from_model_descriptions_and_metadata() {
        assert_eq!(
            parse_credit_multiplier("Vision · 0.30x Credit").as_deref(),
            Some("0.30x")
        );
        assert_eq!(
            parse_credit_multiplier("x0.29 credits").as_deref(),
            Some("0.29x")
        );
        assert_eq!(parse_credit_multiplier("fake model"), None);
        assert_eq!(parse_credit_multiplier("x credits"), None);

        let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, false);
        let events = adapter.parse_line(
            r#"{"jsonrpc":"2.0","id":"acp-session-new","result":{"sessionId":"sid-1","models":{"availableModels":[{"modelId":"auto","name":"Auto","description":"Vision · 0.30x Credit"},{"modelId":"smodel","name":"Sonus","description":"Reasoning · Vision · 8.00x Credit"}]}}}"#,
        );
        let models: Vec<_> = events
            .iter()
            .find_map(|event| match event {
                AgentEvent::ModelsListed { models } => Some(models.clone()),
                _ => None,
            })
            .expect("models listed");
        assert_eq!(models[0].credit_multiplier.as_deref(), Some("0.30x"));
        assert_eq!(models[1].credit_multiplier.as_deref(), Some("8.00x"));

        let mut adapter = AcpAdapter::new(AcpFlavor::CodeBuddy, false);
        let events = adapter.parse_line(
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"config_option_update","configOptions":[{"type":"select","id":"model","category":"model","currentValue":"hy4std","options":[{"value":"hy4std","name":"Hy4","description":"x0.29 credits","_meta":{"credits":"x0.29 credits"}},{"value":"hy4flash-free","name":"Hy4 flash","description":"x0.00 credits","_meta":{"credits":"x0.00 credits"}}]}]}}}"#,
        );
        let models: Vec<_> = events
            .iter()
            .find_map(|event| match event {
                AgentEvent::ModelsListed { models } => Some(models.clone()),
                _ => None,
            })
            .expect("models listed");
        assert_eq!(models[0].credit_multiplier.as_deref(), Some("0.29x"));
        assert_eq!(models[1].credit_multiplier.as_deref(), Some("0.00x"));
    }
}
