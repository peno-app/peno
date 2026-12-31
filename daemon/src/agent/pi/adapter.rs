//! Pi RPC wire events -> provider-neutral [`AgentEvent`]s.
//!
//! Speaks Pi's `--mode rpc` JSONL protocol (see the Pi docs `rpc.md` and
//! `json.md`): `message_update` deltas keyed by `contentIndex`,
//! authoritative `message_end` messages, `tool_execution_*` lifecycle and
//! `agent_settled` as the end of a turn.

use std::collections::{HashMap, HashSet, VecDeque};

use serde_json::{Value, json};

use crate::agent::events::{
    AgentEvent, EffortOption, ModelInfo, PermissionOption, QuestionPrompt, SlashCommand,
    SlashCommandKind, ToolImage, TurnFinished, Usage, tool_image_of, tool_images_of,
};
use crate::agent::provider::SessionAdapter;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BlockKind {
    Text,
    Thinking,
}

#[derive(Debug)]
struct PiBlock {
    kind: BlockKind,
    key: String,
    finalized: bool,
}

#[derive(Debug, Default)]
struct TurnAcc {
    cost: f64,
    has_cost: bool,
    messages: u64,
    usage: Usage,
    /// Context size of the latest assistant message in the turn; `usage` sums
    /// every tool-loop call, so it cannot stand in for context size.
    context_tokens: Option<u64>,
    last_error: Option<String>,
}

/// Stateful decoder for one Pi RPC session.
#[derive(Debug, Default)]
pub struct PiAdapter {
    message_seq: u64,
    blocks: HashMap<u64, PiBlock>,
    emitted_tools: HashSet<String>,
    /// Tool calls emitted but not started yet, used to attach an extension
    /// permission prompt to the matching tool card.
    pending_tool_calls: VecDeque<(String, String)>,
    turn: TurnAcc,
    thinking_level: Option<String>,
}

impl PiAdapter {
    pub fn new() -> Self {
        Self::default()
    }

    fn next_key(&self, prefix: &str, index: u64) -> String {
        format!("{prefix}{}:{index}", self.message_seq)
    }

    /// Decode one JSON value from stdout.
    pub fn parse_value(&mut self, value: &Value) -> Vec<AgentEvent> {
        let Some(kind) = value.get("type").and_then(Value::as_str) else {
            return Vec::new();
        };
        match kind {
            "response" => self.parse_response(value),
            "message_start" => self.parse_message_start(value),
            "message_update" => match value.get("assistantMessageEvent") {
                Some(update) => self.parse_update(update),
                None => Vec::new(),
            },
            "message_end" => self.parse_message_end(value),
            "tool_execution_start" => {
                let Some(tool_call_id) = str_field(value, "toolCallId") else {
                    return Vec::new();
                };
                self.pending_tool_calls
                    .retain(|(call_id, _)| call_id != &tool_call_id);
                let name = str_field(value, "toolName").unwrap_or_else(|| "tool".to_owned());
                let input = value.get("args").cloned().unwrap_or_else(|| json!({}));
                if self.emitted_tools.insert(tool_call_id.clone()) {
                    vec![AgentEvent::ToolCall {
                        tool_use_id: tool_call_id,
                        name,
                        input,
                    }]
                } else {
                    Vec::new()
                }
            }
            "tool_execution_end" => {
                let Some(tool_call_id) = str_field(value, "toolCallId") else {
                    return Vec::new();
                };
                self.pending_tool_calls
                    .retain(|(call_id, _)| call_id != &tool_call_id);
                let content = result_text(value.get("result"));
                let images = result_images(value.get("result"));
                let is_error = value
                    .get("isError")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                vec![AgentEvent::ToolResult {
                    tool_use_id: tool_call_id,
                    content,
                    images,
                    is_error,
                }]
            }
            "agent_settled" => {
                let aborted = value
                    .get("aborted")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                vec![AgentEvent::TurnFinished(self.settle(aborted))]
            }
            "extension_ui_request" => self.parse_extension_ui_request(value),
            "thinking_level_changed" => {
                let Some(level) = value
                    .get("level")
                    .and_then(Value::as_str)
                    .filter(|level| !level.is_empty())
                    .map(str::to_owned)
                else {
                    return Vec::new();
                };
                self.thinking_level = Some(level.clone());
                vec![AgentEvent::ReasoningEffortChanged {
                    selected: Some(level),
                }]
            }
            _ => Vec::new(),
        }
    }

    fn parse_extension_ui_request(&mut self, value: &Value) -> Vec<AgentEvent> {
        let method = value.get("method").and_then(Value::as_str).unwrap_or("");
        let Some(raw_id) = value.get("id") else {
            return Vec::new();
        };
        let request_id = match raw_id {
            Value::String(id) => id.clone(),
            other => other.to_string(),
        };
        let title = value
            .get("title")
            .and_then(Value::as_str)
            .filter(|title| !title.is_empty())
            .unwrap_or("Select an option")
            .to_owned();
        let (tool_use_id, tool_name) = self
            .pending_tool_calls
            .front()
            .cloned()
            .map(|(id, name)| (Some(id), name))
            .unwrap_or((None, "Tool".to_owned()));
        let (question, header, options, reply_id, key) = match method {
            "select" => {
                let options: Vec<PermissionOption> = value
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|list| {
                        list.iter()
                            .filter_map(Value::as_str)
                            .map(|option| PermissionOption {
                                option_id: option.to_owned(),
                                name: option.to_owned(),
                                kind: if is_reject_choice(option) {
                                    "reject_once".to_owned()
                                } else {
                                    "allow_once".to_owned()
                                },
                                description: None,
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if options.is_empty() {
                    return Vec::new();
                }
                (title, None, options, raw_id.clone(), "value".to_owned())
            }
            "confirm" => {
                let message = value
                    .get("message")
                    .and_then(Value::as_str)
                    .filter(|message| !message.is_empty());
                let question = match message {
                    Some(message) => format!("{title} · {message}"),
                    None => title,
                };
                (
                    question,
                    None,
                    vec![
                        PermissionOption {
                            option_id: "true".to_owned(),
                            name: "Yes".to_owned(),
                            kind: "allow_once".to_owned(),
                            description: None,
                        },
                        PermissionOption {
                            option_id: "false".to_owned(),
                            name: "No".to_owned(),
                            kind: "reject_once".to_owned(),
                            description: None,
                        },
                    ],
                    json!({ "id": raw_id.clone(), "method": "confirm" }),
                    "confirm".to_owned(),
                )
            }
            _ => return Vec::new(),
        };
        vec![AgentEvent::QuestionRequest {
            request_id,
            raw_id: Some(reply_id),
            tool_name,
            input: json!({ "prompt": question }),
            description: Some(question.clone()),
            tool_use_id,
            questions: vec![QuestionPrompt {
                key,
                question,
                header,
                options,
                multi_select: false,
            }],
            via_permission: false,
            answer_as_message: false,
        }]
    }

    fn parse_response(&mut self, value: &Value) -> Vec<AgentEvent> {
        let command = value.get("command").and_then(Value::as_str).unwrap_or("");
        let success = value
            .get("success")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        match (command, success) {
            ("get_state", true) => {
                let Some(data) = value.get("data") else {
                    return Vec::new();
                };
                let session_id = data
                    .get("sessionId")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let model = data
                    .get("model")
                    .and_then(|model| {
                        model
                            .get("id")
                            .and_then(Value::as_str)
                            .or_else(|| model.get("name").and_then(Value::as_str))
                    })
                    .filter(|model| !model.is_empty() && *model != "unknown")
                    .map(str::to_owned);
                let mut events = Vec::new();
                if let Some(level) = data
                    .get("thinkingLevel")
                    .and_then(Value::as_str)
                    .filter(|level| !level.is_empty())
                    .map(str::to_owned)
                {
                    self.thinking_level = Some(level.clone());
                    events.push(AgentEvent::ReasoningEffortChanged {
                        selected: Some(level),
                    });
                }
                if session_id.is_some() || model.is_some() {
                    events.push(AgentEvent::SessionStarted {
                        session_id,
                        model,
                        cwd: None,
                    });
                }
                events
            }
            ("get_available_thinking_levels", true) => {
                let levels: Vec<EffortOption> = value
                    .get("data")
                    .and_then(|data| data.get("levels"))
                    .and_then(Value::as_array)
                    .map(|levels| {
                        levels
                            .iter()
                            .filter_map(Value::as_str)
                            .filter(|level| !level.is_empty())
                            .map(|level| EffortOption {
                                id: level.to_owned(),
                                label: level.to_owned(),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if levels.is_empty() {
                    return Vec::new();
                }
                vec![AgentEvent::ReasoningEffortsListed {
                    config_id: None,
                    options: levels,
                    selected: self.thinking_level.clone(),
                    allow_default: false,
                }]
            }
            ("get_available_models", true) => {
                let models: Vec<ModelInfo> = value
                    .get("data")
                    .and_then(|data| data.get("models"))
                    .and_then(Value::as_array)
                    .map(|models| {
                        models
                            .iter()
                            .filter_map(|model| {
                                let id = model.get("id").and_then(Value::as_str)?;
                                let provider = model
                                    .get("provider")
                                    .and_then(Value::as_str)
                                    .map(str::to_owned);
                                let name = model
                                    .get("name")
                                    .and_then(Value::as_str)
                                    .filter(|name| !name.is_empty())
                                    .unwrap_or(id);
                                Some(ModelInfo {
                                    id: id.to_owned(),
                                    provider,
                                    name: name.to_owned(),
                                    resolved: None,
                                    context_window: model
                                        .get("contextWindow")
                                        .or_else(|| model.get("context_window"))
                                        .and_then(Value::as_u64)
                                        .filter(|window| *window > 0),
                                    credit_multiplier: None,
                                    reasoning_efforts: Vec::new(),
                                    default_effort: None,
                                    is_default: false,
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                vec![AgentEvent::ModelsListed { models }]
            }
            ("get_commands", true) => {
                let commands = value
                    .get("data")
                    .and_then(|data| data.get("commands"))
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| {
                                let raw_name = item.get("name").and_then(Value::as_str)?;
                                if raw_name.is_empty() {
                                    return None;
                                }
                                let (name, kind) = match raw_name.strip_prefix("skill:") {
                                    Some(rest) if !rest.is_empty() => {
                                        (rest, SlashCommandKind::Skill)
                                    }
                                    _ => (raw_name, SlashCommandKind::Command),
                                };
                                let description = item
                                    .get("description")
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .to_owned();
                                Some(SlashCommand {
                                    name: name.to_owned(),
                                    description,
                                    kind,
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                vec![AgentEvent::SlashCommandsListed { commands }]
            }
            ("steer", true) => vec![AgentEvent::SteerSettled {
                accepted: true,
                error: None,
            }],
            ("steer", false) => vec![AgentEvent::SteerSettled {
                accepted: false,
                error: Some(
                    value
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("Pi refused to steer the active run")
                        .to_owned(),
                ),
            }],
            ("prompt", false) => {
                // The prompt was rejected before a run started (e.g. no model
                // configured); surface it and finish the turn.
                self.turn = TurnAcc::default();
                self.blocks.clear();
                let message = value
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("Pi rejected the prompt")
                    .to_owned();
                vec![AgentEvent::TurnFinished(TurnFinished {
                    subtype: "error".to_owned(),
                    is_error: true,
                    result_text: message,
                    session_id: None,
                    total_cost_usd: None,
                    num_turns: None,
                    duration_ms: None,
                    usage: Usage::default(),
                    context_window: None,
                    context_tokens: None,
                })]
            }
            _ => Vec::new(),
        }
    }

    fn parse_message_start(&mut self, value: &Value) -> Vec<AgentEvent> {
        let Some(message) = value.get("message") else {
            return Vec::new();
        };
        if message.get("role").and_then(Value::as_str) != Some("assistant") {
            return Vec::new();
        }
        self.message_seq += 1;
        self.blocks.clear();
        let model = message
            .get("model")
            .and_then(Value::as_str)
            .filter(|model| !model.is_empty())
            .map(str::to_owned);
        match model {
            Some(model) => vec![AgentEvent::SessionStarted {
                session_id: None,
                model: Some(model),
                cwd: None,
            }],
            None => Vec::new(),
        }
    }

    fn parse_update(&mut self, update: &Value) -> Vec<AgentEvent> {
        let kind = update.get("type").and_then(Value::as_str).unwrap_or("");
        let index = update
            .get("contentIndex")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        match kind {
            "text_start" => self.start_block(index, BlockKind::Text),
            "thinking_start" => self.start_block(index, BlockKind::Thinking),
            "text_delta" => {
                let delta = update.get("delta").and_then(Value::as_str).unwrap_or("");
                self.delta_block(index, BlockKind::Text, delta)
            }
            "thinking_delta" => {
                let delta = update.get("delta").and_then(Value::as_str).unwrap_or("");
                self.delta_block(index, BlockKind::Thinking, delta)
            }
            "text_end" => {
                let content = update
                    .get("content")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                self.end_block(index, BlockKind::Text, content)
            }
            "thinking_end" => {
                let content = update
                    .get("content")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                self.end_block(index, BlockKind::Thinking, content)
            }
            "toolcall_end" => {
                let Some(tool_call) = update.get("toolCall") else {
                    return Vec::new();
                };
                self.tool_call_event(tool_call).into_iter().collect()
            }
            _ => Vec::new(),
        }
    }

    fn start_block(&mut self, index: u64, kind: BlockKind) -> Vec<AgentEvent> {
        let prefix = match kind {
            BlockKind::Text => "t",
            BlockKind::Thinking => "k",
        };
        let key = self.next_key(prefix, index);
        self.blocks.insert(
            index,
            PiBlock {
                kind,
                key: key.clone(),
                finalized: false,
            },
        );
        match kind {
            BlockKind::Text => vec![AgentEvent::TextStart { key }],
            BlockKind::Thinking => vec![AgentEvent::ThinkingStart { key }],
        }
    }

    fn delta_block(&mut self, index: u64, kind: BlockKind, delta: &str) -> Vec<AgentEvent> {
        if delta.is_empty() {
            return Vec::new();
        }
        let mut events = Vec::new();
        let exists = self
            .blocks
            .get(&index)
            .is_some_and(|block| block.kind == kind);
        if !exists {
            events.extend(self.start_block(index, kind));
        }
        let Some(block) = self.blocks.get(&index) else {
            return events;
        };
        let key = block.key.clone();
        match kind {
            BlockKind::Text => events.push(AgentEvent::TextDelta {
                key,
                text: delta.to_owned(),
            }),
            BlockKind::Thinking => events.push(AgentEvent::ThinkingDelta {
                key,
                text: delta.to_owned(),
            }),
        }
        events
    }

    fn end_block(&mut self, index: u64, kind: BlockKind, content: String) -> Vec<AgentEvent> {
        let existing = self.blocks.get_mut(&index);
        match existing {
            Some(block) if block.kind == kind => {
                if block.finalized {
                    return Vec::new();
                }
                block.finalized = true;
                let key = block.key.clone();
                match kind {
                    BlockKind::Text => vec![AgentEvent::TextComplete {
                        key: Some(key),
                        text: content,
                    }],
                    BlockKind::Thinking => vec![AgentEvent::ThinkingComplete {
                        key: Some(key),
                        text: content,
                    }],
                }
            }
            _ => {
                let prefix = match kind {
                    BlockKind::Text => "t",
                    BlockKind::Thinking => "k",
                };
                let key = self.next_key(prefix, index);
                self.blocks.insert(
                    index,
                    PiBlock {
                        kind,
                        key,
                        finalized: true,
                    },
                );
                match kind {
                    BlockKind::Text => vec![AgentEvent::TextComplete {
                        key: None,
                        text: content,
                    }],
                    BlockKind::Thinking => vec![AgentEvent::ThinkingComplete {
                        key: None,
                        text: content,
                    }],
                }
            }
        }
    }

    fn tool_call_event(&mut self, tool_call: &Value) -> Option<AgentEvent> {
        let id = str_field(tool_call, "id")?;
        if !self.emitted_tools.insert(id.clone()) {
            return None;
        }
        let name = str_field(tool_call, "name").unwrap_or_else(|| "tool".to_owned());
        self.pending_tool_calls
            .push_back((id.clone(), name.clone()));
        let input = tool_call
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));
        Some(AgentEvent::ToolCall {
            tool_use_id: id,
            name,
            input,
        })
    }

    fn parse_message_end(&mut self, value: &Value) -> Vec<AgentEvent> {
        let Some(message) = value.get("message") else {
            return Vec::new();
        };
        let role = message.get("role").and_then(Value::as_str).unwrap_or("");
        match role {
            "assistant" => self.parse_assistant_end(message),
            "toolResult" => {
                let Some(tool_call_id) = str_field(message, "toolCallId") else {
                    return Vec::new();
                };
                let content = result_text(message.get("content"));
                let images = result_images(message.get("content"));
                let is_error = message
                    .get("isError")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                vec![AgentEvent::ToolResult {
                    tool_use_id: tool_call_id,
                    content,
                    images,
                    is_error,
                }]
            }
            _ => Vec::new(),
        }
    }

    fn parse_assistant_end(&mut self, message: &Value) -> Vec<AgentEvent> {
        self.turn.messages += 1;
        if let Some(usage) = message.get("usage") {
            let n = |key: &str| usage.get(key).and_then(Value::as_u64).unwrap_or(0);
            let message_usage = Usage {
                input_tokens: n("input"),
                output_tokens: n("output"),
                cache_read_input_tokens: n("cacheRead"),
                cache_creation_input_tokens: n("cacheWrite"),
            };
            if let Some(tokens) = message_usage.context_tokens() {
                self.turn.context_tokens = Some(tokens);
            }
            self.turn.usage.input_tokens += message_usage.input_tokens;
            self.turn.usage.output_tokens += message_usage.output_tokens;
            self.turn.usage.cache_read_input_tokens += message_usage.cache_read_input_tokens;
            self.turn.usage.cache_creation_input_tokens +=
                message_usage.cache_creation_input_tokens;
            if let Some(total) = usage
                .get("cost")
                .and_then(|cost| cost.get("total"))
                .and_then(Value::as_f64)
            {
                self.turn.cost += total;
                self.turn.has_cost = true;
            }
        }
        if let Some(error) = message
            .get("errorMessage")
            .and_then(Value::as_str)
            .filter(|error| !error.is_empty())
        {
            self.turn.last_error = Some(error.to_owned());
        }

        let mut events = Vec::new();
        if let Some(content) = message.get("content").and_then(Value::as_array) {
            for (position, block) in content.iter().enumerate() {
                let index = position as u64;
                match block.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        let text = block
                            .get("text")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        if let Some(event) = self.finish_from_message(index, BlockKind::Text, text)
                        {
                            events.push(event);
                        }
                    }
                    Some("thinking") => {
                        let text = block
                            .get("thinking")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        if let Some(event) =
                            self.finish_from_message(index, BlockKind::Thinking, text)
                        {
                            events.push(event);
                        }
                    }
                    Some("toolCall") => {
                        if let Some(event) = self.tool_call_event(block) {
                            events.push(event);
                        }
                    }
                    _ => {}
                }
            }
        }
        events
    }

    /// `message_end` carries the authoritative content. Blocks already ended by
    /// `text_end` / `thinking_end` are skipped; unstreamed or unknown blocks
    /// become complete events.
    fn finish_from_message(
        &mut self,
        index: u64,
        kind: BlockKind,
        content: String,
    ) -> Option<AgentEvent> {
        match self.blocks.get_mut(&index) {
            Some(block) if block.kind == kind => {
                if block.finalized {
                    return None;
                }
                block.finalized = true;
                let key = block.key.clone();
                match kind {
                    BlockKind::Text => Some(AgentEvent::TextComplete {
                        key: Some(key),
                        text: content,
                    }),
                    BlockKind::Thinking => Some(AgentEvent::ThinkingComplete {
                        key: Some(key),
                        text: content,
                    }),
                }
            }
            _ => {
                let prefix = match kind {
                    BlockKind::Text => "t",
                    BlockKind::Thinking => "k",
                };
                let key = self.next_key(prefix, index);
                self.blocks.insert(
                    index,
                    PiBlock {
                        kind,
                        key,
                        finalized: true,
                    },
                );
                match kind {
                    BlockKind::Text => Some(AgentEvent::TextComplete {
                        key: None,
                        text: content,
                    }),
                    BlockKind::Thinking => Some(AgentEvent::ThinkingComplete {
                        key: None,
                        text: content,
                    }),
                }
            }
        }
    }

    fn settle(&mut self, aborted: bool) -> TurnFinished {
        let turn = std::mem::take(&mut self.turn);
        self.blocks.clear();
        self.emitted_tools.clear();
        self.pending_tool_calls.clear();
        let cost = if turn.has_cost { Some(turn.cost) } else { None };
        let num_turns = (turn.messages > 0).then_some(turn.messages);
        let (subtype, is_error, result_text) = if aborted {
            ("error_during_execution".to_owned(), true, String::new())
        } else if let Some(error) = turn.last_error {
            ("error".to_owned(), true, error)
        } else {
            ("success".to_owned(), false, String::new())
        };
        TurnFinished {
            subtype,
            is_error,
            result_text,
            session_id: None,
            total_cost_usd: cost,
            num_turns,
            duration_ms: None,
            usage: turn.usage,
            context_window: None,
            context_tokens: turn.context_tokens,
        }
    }
}

impl SessionAdapter for PiAdapter {
    fn parse_line(&mut self, line: &str) -> Vec<AgentEvent> {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            return Vec::new();
        };
        self.parse_value(&value)
    }
}

fn is_reject_choice(option: &str) -> bool {
    matches!(
        option.trim().to_ascii_lowercase().as_str(),
        "deny" | "block" | "cancel" | "no" | "reject"
    )
}

fn str_field(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// Extract plain text from a Pi tool result: a string, or `{content: [...]}`.
fn result_images(value: Option<&Value>) -> Vec<ToolImage> {
    let Some(value) = value else {
        return Vec::new();
    };
    match value {
        Value::Array(blocks) => tool_images_of(blocks),
        Value::Object(map) => {
            if let Some(image) = tool_image_of(value) {
                vec![image]
            } else if let Some(content) = map.get("content") {
                result_images(Some(content))
            } else {
                Vec::new()
            }
        }
        _ => Vec::new(),
    }
}

fn result_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter_map(|block| match block {
                Value::String(text) => Some(text.clone()),
                Value::Object(_) => block.get("text").and_then(Value::as_str).map(str::to_owned),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Some(Value::Object(map)) => {
            if let Some(content) = map.get("content") {
                result_text(Some(content))
            } else {
                String::new()
            }
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(adapter: &mut PiAdapter, records: &[Value]) -> Vec<AgentEvent> {
        let mut events = Vec::new();
        for record in records {
            events.extend(adapter.parse_value(record));
        }
        events
    }

    #[test]
    fn extension_ui_select_prompts_for_tool_permission() {
        let mut adapter = PiAdapter::new();
        let events = feed(
            &mut adapter,
            &[
                json!({"type":"message_end","message":{"role":"assistant","content":[{"type":"toolCall","id":"call-1","name":"write","arguments":{"path":"note.txt"}}]}}),
                json!({"type":"extension_ui_request","id":"ext-1","method":"select","title":"Allow write?","options":["Allow once","Always allow for this session","Deny"]}),
                json!({"type":"extension_ui_request","id":"notify-1","method":"notify","message":"ignored"}),
            ],
        );
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::ToolCall { tool_use_id, name, .. } if tool_use_id == "call-1" && name == "write"
        )));
        let Some(AgentEvent::QuestionRequest {
            request_id,
            raw_id,
            tool_name,
            tool_use_id,
            questions,
            ..
        }) = events
            .iter()
            .find(|event| matches!(event, AgentEvent::QuestionRequest { .. }))
        else {
            panic!("expected question request: {events:#?}");
        };
        assert_eq!(request_id, "ext-1");
        assert_eq!(raw_id.as_ref(), Some(&json!("ext-1")));
        assert_eq!(tool_name, "write");
        assert_eq!(tool_use_id.as_deref(), Some("call-1"));
        assert_eq!(questions.len(), 1);
        assert_eq!(questions[0].question, "Allow write?");
        assert_eq!(
            questions[0]
                .options
                .iter()
                .map(|option| option.kind.as_str())
                .collect::<Vec<_>>(),
            ["allow_once", "allow_once", "reject_once"]
        );
        assert_eq!(events.len(), 2);
    }

    #[test]
    fn streams_text_and_settles_turn_with_cost() {
        let mut adapter = PiAdapter::new();
        let events = feed(
            &mut adapter,
            &[
                json!({"type":"response","command":"get_state","success":true,"data":{"sessionId":"sess-1","model":{"id":"m1"}}}),
                json!({"type":"message_start","message":{"role":"assistant","content":[],"model":"m1"}}),
                json!({"type":"message_update","assistantMessageEvent":{"type":"text_start","contentIndex":0}}),
                json!({"type":"message_update","assistantMessageEvent":{"type":"text_delta","contentIndex":0,"delta":"Hel"}}),
                json!({"type":"message_update","assistantMessageEvent":{"type":"text_end","contentIndex":0,"content":"Hello!"}}),
                json!({"type":"message_end","message":{"role":"assistant","content":[{"type":"text","text":"Hello!"}],"usage":{"input":10,"output":5,"cacheRead":0,"cacheWrite":0,"cost":{"total":0.002}}}}),
                json!({"type":"agent_settled","aborted":false}),
            ],
        );
        assert!(matches!(
            &events[0],
            AgentEvent::SessionStarted { session_id: Some(id), model: Some(model), .. } if id == "sess-1" && model == "m1"
        ));
        let start_key = events
            .iter()
            .find_map(|event| match event {
                AgentEvent::TextStart { key } => Some(key.clone()),
                _ => None,
            })
            .expect("text start");
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::TextDelta { key, text } if *key == start_key && text == "Hel"
        )));
        // text_end finalizes; message_end must not emit a second complete.
        let completes: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                AgentEvent::TextComplete { key, text } => Some((key.clone(), text.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(completes, vec![(Some(start_key), "Hello!".to_owned())]);
        match events.last() {
            Some(AgentEvent::TurnFinished(info)) => {
                assert_eq!(info.subtype, "success");
                assert!(!info.is_error);
                assert_eq!(info.total_cost_usd, Some(0.002));
                assert_eq!(info.num_turns, Some(1));
                assert_eq!(info.usage.input_tokens, 10);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn turn_context_uses_last_message_usage_not_accumulated_total() {
        let mut adapter = PiAdapter::new();
        let events = feed(
            &mut adapter,
            &[
                json!({"type":"message_start","message":{"role":"assistant","content":[]}}),
                json!({"type":"message_end","message":{"role":"assistant","content":[{"type":"text","text":"a"}],"usage":{"input":100,"output":10,"cacheRead":900,"cacheWrite":0}}}),
                json!({"type":"message_start","message":{"role":"assistant","content":[]}}),
                json!({"type":"message_end","message":{"role":"assistant","content":[{"type":"text","text":"b"}],"usage":{"input":20,"output":5,"cacheRead":1000,"cacheWrite":50}}}),
                json!({"type":"agent_settled","aborted":false}),
            ],
        );
        match events.last() {
            Some(AgentEvent::TurnFinished(info)) => {
                assert_eq!(info.usage.input_tokens, 120);
                assert_eq!(info.usage.cache_read_input_tokens, 1900);
                assert_eq!(info.usage.cache_creation_input_tokens, 50);
                assert_eq!(info.context_tokens, Some(1075));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn tool_call_and_execution_map_to_one_card_and_result() {
        let mut adapter = PiAdapter::new();
        let events = feed(
            &mut adapter,
            &[
                json!({"type":"message_start","message":{"role":"assistant","content":[]}}),
                json!({"type":"message_update","assistantMessageEvent":{"type":"toolcall_end","contentIndex":1,"toolCall":{"type":"toolCall","id":"call_1","name":"write","arguments":{"path":"note.txt"}}}}),
                json!({"type":"tool_execution_start","toolCallId":"call_1","toolName":"write","args":{"path":"note.txt"}}),
                json!({"type":"tool_execution_end","toolCallId":"call_1","toolName":"write","result":{"content":[{"type":"text","text":"File created: note.txt"}]},"isError":false}),
                json!({"type":"message_end","message":{"role":"assistant","content":[{"type":"toolCall","id":"call_1","name":"write","arguments":{"path":"note.txt"}}]}}),
                json!({"type":"agent_settled","aborted":false}),
            ],
        );
        let calls = events
            .iter()
            .filter(|event| matches!(event, AgentEvent::ToolCall { .. }))
            .count();
        assert_eq!(calls, 1, "tool call emitted once: {events:#?}");
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::ToolResult { tool_use_id, content, images, is_error }
                if tool_use_id == "call_1" && content == "File created: note.txt" && !is_error
        )));
    }

    #[test]
    fn aborted_settle_finishes_turn_as_interrupted() {
        let mut adapter = PiAdapter::new();
        let events = feed(
            &mut adapter,
            &[
                json!({"type":"message_start","message":{"role":"assistant","content":[]}}),
                json!({"type":"message_update","assistantMessageEvent":{"type":"text_start","contentIndex":0}}),
                json!({"type":"message_update","assistantMessageEvent":{"type":"text_delta","contentIndex":0,"delta":"partial"}}),
                json!({"type":"agent_settled","aborted":true}),
            ],
        );
        assert!(matches!(
            events.last(),
            Some(AgentEvent::TurnFinished(info)) if info.is_error && info.subtype == "error_during_execution"
        ));
        // A fresh turn starts clean.
        let next = feed(
            &mut adapter,
            &[
                json!({"type":"message_start","message":{"role":"assistant","content":[]}}),
                json!({"type":"message_update","assistantMessageEvent":{"type":"text_end","contentIndex":0,"content":"ok"}}),
                json!({"type":"agent_settled","aborted":false}),
            ],
        );
        assert!(next.iter().any(|event| matches!(
            event,
            AgentEvent::TextComplete { text, .. } if text == "ok"
        )));
    }

    #[test]
    fn thinking_levels_and_changes_become_events() {
        let mut adapter = PiAdapter::new();
        let events = feed(
            &mut adapter,
            &[
                json!({"type":"response","command":"get_state","success":true,"data":{"sessionId":"sess-1","model":{"id":"m1"},"thinkingLevel":"medium"}}),
                json!({"type":"response","command":"get_available_thinking_levels","success":true,"data":{"levels":["off","low","medium","high"]}}),
                json!({"type":"thinking_level_changed","level":"high"}),
            ],
        );
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::ReasoningEffortsListed {
                config_id,
                options,
                selected,
                allow_default,
            } if config_id.is_none()
                && options.len() == 4
                && selected.as_deref() == Some("medium")
                && !allow_default
        )));
        assert!(matches!(
            events.last(),
            Some(AgentEvent::ReasoningEffortChanged { selected: Some(level) }) if level == "high"
        ));
    }

    #[test]
    fn get_commands_response_becomes_slash_command_catalog() {
        let mut adapter = PiAdapter::new();
        let events = adapter.parse_value(&json!({
            "type": "response",
            "command": "get_commands",
            "success": true,
            "data": {
                "commands": [
                    {"name": "review", "description": "Review the changes", "source": "prompt"},
                    {"name": "fix-tests", "description": "Fix failing tests"},
                    {"name": "skill:deploy", "description": "Deploy the app"}
                ]
            }
        }));
        match events.as_slice() {
            [AgentEvent::SlashCommandsListed { commands }] => {
                assert_eq!(commands.len(), 3);
                assert_eq!(commands[0].name, "review");
                assert_eq!(commands[0].description, "Review the changes");
                assert_eq!(commands[0].kind, SlashCommandKind::Command);
                assert_eq!(commands[1].name, "fix-tests");
                assert_eq!(commands[2].name, "deploy");
                assert_eq!(commands[2].description, "Deploy the app");
                assert_eq!(commands[2].kind, SlashCommandKind::Skill);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn available_models_response_becomes_catalog() {
        let mut adapter = PiAdapter::new();
        let events = feed(
            &mut adapter,
            &[json!({
                "type": "response",
                "command": "get_available_models",
                "success": true,
                "data": {"models": [
                    {"id": "fake-pi-model", "name": "Fake Pi One", "provider": "fake"},
                    {"id": "fake-pi-two", "provider": "fake"}
                ]}
            })],
        );
        match events.as_slice() {
            [AgentEvent::ModelsListed { models }] => {
                assert_eq!(models.len(), 2);
                assert_eq!(models[0].key(), "fake/fake-pi-model");
                assert_eq!(models[0].name, "Fake Pi One");
                assert_eq!(models[1].name, "fake-pi-two");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn rejected_prompt_finishes_turn_with_error() {
        let mut adapter = PiAdapter::new();
        let events = feed(
            &mut adapter,
            &[
                json!({"type":"response","command":"prompt","success":false,"error":"No API key found"}),
            ],
        );
        assert!(matches!(
            events.as_slice(),
            [AgentEvent::TurnFinished(info)] if info.is_error && info.result_text.contains("No API key")
        ));
    }

    #[test]
    fn steer_response_maps_to_steer_settled() {
        let mut adapter = PiAdapter::new();
        let accepted = feed(
            &mut adapter,
            &[json!({"type":"response","command":"steer","success":true})],
        );
        assert!(
            accepted
                .iter()
                .any(|event| matches!(event, AgentEvent::SteerSettled { accepted: true, .. }))
        );
        let rejected = feed(
            &mut adapter,
            &[
                json!({"type":"response","command":"steer","success":false,"error":"Unknown command: steer"}),
            ],
        );
        assert!(rejected.iter().any(|event| matches!(
            event,
            AgentEvent::SteerSettled { accepted: false, error: Some(error) }
                if error.contains("Unknown command")
        )));
    }
}
