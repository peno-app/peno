//! Claude Code wire events -> provider-neutral [`AgentEvent`]s.
//!
//! This is where the Claude-specific streaming assembly lives: message
//! contexts, content block indices, partial text/thinking blocks and the final
//! `assistant` frames that reconcile them. The generic reducer never sees any
//! of this.

use std::collections::HashMap;

use serde_json::Value;

use super::protocol::{
    self, ContentBlock, Delta, Event, PermissionRequest, StreamEvent, TurnResult,
};
use crate::agent::events::{
    AgentEvent, ModelInfo, PermissionOption, QuestionPrompt, SlashCommand, SlashCommandKind,
    TurnFinished,
};
use crate::agent::provider::SessionAdapter;
use crate::agent::reducer::NoticeTone;

#[derive(Debug)]
enum BlockRef {
    Text(String),
    Thinking(String),
    Other,
}

#[derive(Debug)]
struct OpenBlock {
    key: String,
    finalized: bool,
}

/// Stateful decoder for one Claude Code session.
#[derive(Debug, Default)]
pub struct ClaudeAdapter {
    /// Sequence number of the current assistant message (keys must stay unique
    /// even when `message_start` carries no id).
    message_seq: u64,
    blocks: HashMap<usize, BlockRef>,
    open_text: Option<OpenBlock>,
    open_thinking: Option<OpenBlock>,
    /// Context size of the latest main-agent assistant message. The `result`
    /// usage sums every tool-loop call, so it cannot stand in for context size.
    last_context_tokens: Option<u64>,
}

fn claude_question_prompts(input: &Value) -> Vec<QuestionPrompt> {
    let Some(list) = input.get("questions").and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|item| {
            let question = item
                .get("question")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|question| !question.is_empty())?
                .to_owned();
            let header = item
                .get("header")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|header| !header.is_empty())
                .map(str::to_owned);
            let options = item
                .get("options")
                .and_then(Value::as_array)
                .map(|options| {
                    options
                        .iter()
                        .filter_map(|option| {
                            let label = option
                                .get("label")
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .filter(|label| !label.is_empty())?
                                .to_owned();
                            Some(PermissionOption {
                                option_id: label.clone(),
                                name: label,
                                kind: "allow_once".to_owned(),
                                description: option
                                    .get("description")
                                    .and_then(Value::as_str)
                                    .filter(|description| !description.is_empty())
                                    .map(str::to_owned),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let multi_select = item
                .get("multiSelect")
                .or_else(|| item.get("multi_select"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            Some(QuestionPrompt {
                key: question.clone(),
                question,
                header,
                options,
                multi_select,
            })
        })
        .collect()
}

impl ClaudeAdapter {
    pub fn new() -> Self {
        Self::default()
    }

    fn next_key(&mut self, prefix: &str, index: usize) -> String {
        format!("{prefix}{}:{index}", self.message_seq)
    }

    /// Translate one protocol event into provider-neutral events.
    pub fn parse_event(&mut self, event: Event) -> Vec<AgentEvent> {
        match event {
            Event::Init {
                session_id,
                model,
                cwd,
                slash_commands,
                skills,
                ..
            } => {
                let mut events = vec![AgentEvent::SessionStarted {
                    session_id,
                    model,
                    cwd,
                }];
                let skill_names: std::collections::HashSet<String> = skills
                    .iter()
                    .map(|name| name.to_ascii_lowercase())
                    .collect();
                let mut commands: Vec<SlashCommand> = slash_commands
                    .into_iter()
                    .filter(|name| !skill_names.contains(&name.to_ascii_lowercase()))
                    .map(|name| SlashCommand {
                        name,
                        description: String::new(),
                        kind: SlashCommandKind::Command,
                    })
                    .collect();
                commands.extend(skills.into_iter().map(|name| SlashCommand {
                    name,
                    description: String::new(),
                    kind: SlashCommandKind::Skill,
                }));
                if !commands.is_empty() {
                    events.push(AgentEvent::SlashCommandsListed { commands });
                }
                events
            }
            Event::Status { .. } | Event::SystemOther { .. } => Vec::new(),
            Event::PermissionDenied { tool_name, message } => {
                let name = tool_name.unwrap_or_else(|| "tool".to_owned());
                let text = match message {
                    Some(message) if !message.is_empty() => {
                        format!("{name} was not allowed and was denied by Claude Code: {message}")
                    }
                    _ => format!("{name} was not allowed and was denied by Claude Code"),
                };
                vec![AgentEvent::Notice {
                    text,
                    tone: NoticeTone::Warning,
                }]
            }
            Event::Stream(stream) => self.parse_stream(stream),
            Event::Assistant {
                message_id,
                blocks,
                parent_tool_use_id,
                usage,
                ..
            } => {
                if parent_tool_use_id.is_none()
                    && let Some(tokens) = usage.and_then(|usage| usage.context_tokens())
                {
                    self.last_context_tokens = Some(tokens);
                }
                self.parse_assistant(message_id, blocks)
            }
            Event::ToolResult {
                tool_use_id,
                content,
                images,
                is_error,
                ..
            } => vec![AgentEvent::ToolResult {
                tool_use_id,
                content,
                images,
                is_error,
            }],
            Event::CanUseTool(request) => self.can_use_tool_events(request),
            Event::ControlResponse {
                request_id,
                success,
                response,
            } => {
                if request_id
                    .as_deref()
                    .is_some_and(|id| id.starts_with(protocol::SET_PERMISSION_MODE_ID_PREFIX))
                {
                    let id = request_id.unwrap_or_default();
                    if success {
                        let mode = response
                            .get("response")
                            .and_then(|payload| payload.get("mode"))
                            .and_then(Value::as_str)
                            .and_then(super::permission_mode_from_agent);
                        let mut events = Vec::new();
                        if let Some(mode) = mode {
                            events.push(AgentEvent::PermissionModeChanged { mode: Some(mode) });
                        }
                        events.push(AgentEvent::PermissionModeRequestSucceeded { request_id: id });
                        events
                    } else {
                        let message = response
                            .get("error")
                            .and_then(Value::as_str)
                            .unwrap_or("unknown error");
                        vec![AgentEvent::PermissionModeRequestFailed {
                            request_id: id,
                            message: format!("Claude: {message}"),
                            busy: false,
                        }]
                    }
                } else if request_id
                    .as_deref()
                    .is_some_and(|id| id.starts_with(protocol::SET_MODEL_ID_PREFIX))
                {
                    let error = (!success).then(|| {
                        response
                            .get("error")
                            .and_then(Value::as_str)
                            .unwrap_or("unknown error")
                            .to_owned()
                    });
                    vec![AgentEvent::ModelSwitchSettled { error }]
                } else {
                    models_from_control_response(success, &response)
                }
            }
            Event::Result(result) => vec![AgentEvent::TurnFinished(self.turn_finished(result))],
            Event::Unknown => Vec::new(),
        }
    }

    fn parse_stream(&mut self, event: StreamEvent) -> Vec<AgentEvent> {
        match event {
            StreamEvent::MessageStart { id: _, model } => {
                self.message_seq += 1;
                self.blocks.clear();
                self.open_text = None;
                self.open_thinking = None;
                match model {
                    Some(model) => vec![AgentEvent::SessionStarted {
                        session_id: None,
                        model: Some(model),
                        cwd: None,
                    }],
                    None => Vec::new(),
                }
            }
            StreamEvent::ContentBlockStart { index, block } => match block {
                ContentBlock::Text { .. } => {
                    let key = self.next_key("t", index);
                    self.blocks.insert(index, BlockRef::Text(key.clone()));
                    self.open_text = Some(OpenBlock {
                        key: key.clone(),
                        finalized: false,
                    });
                    vec![AgentEvent::TextStart { key }]
                }
                ContentBlock::Thinking { .. } => {
                    let key = self.next_key("k", index);
                    self.blocks.insert(index, BlockRef::Thinking(key.clone()));
                    self.open_thinking = Some(OpenBlock {
                        key: key.clone(),
                        finalized: false,
                    });
                    vec![AgentEvent::ThinkingStart { key }]
                }
                ContentBlock::ToolUse { .. } => {
                    self.blocks.insert(index, BlockRef::Other);
                    Vec::new()
                }
                ContentBlock::Other { .. } => {
                    self.blocks.insert(index, BlockRef::Other);
                    Vec::new()
                }
            },
            StreamEvent::ContentBlockDelta { index, delta } => match delta {
                Delta::Text(text) => {
                    if text.is_empty() {
                        return Vec::new();
                    }
                    match self.blocks.get(&index) {
                        Some(BlockRef::Text(key)) => vec![AgentEvent::TextDelta {
                            key: key.clone(),
                            text,
                        }],
                        _ => Vec::new(),
                    }
                }
                Delta::Thinking(text) => {
                    if text.is_empty() {
                        return Vec::new();
                    }
                    match self.blocks.get(&index) {
                        Some(BlockRef::Thinking(key)) => vec![AgentEvent::ThinkingDelta {
                            key: key.clone(),
                            text,
                        }],
                        _ => Vec::new(),
                    }
                }
                Delta::InputJson(_) | Delta::Other => Vec::new(),
            },
            StreamEvent::ContentBlockStop { .. }
            | StreamEvent::MessageDelta { .. }
            | StreamEvent::MessageStop
            | StreamEvent::Other => Vec::new(),
        }
    }

    fn parse_assistant(
        &mut self,
        message_id: Option<String>,
        blocks: Vec<ContentBlock>,
    ) -> Vec<AgentEvent> {
        let mut events = Vec::new();
        if message_id.is_some() && self.blocks.is_empty() {
            // An assistant frame without a preceding `message_start` (for
            // example a transcript row): start a fresh message context so keys
            // stay unique.
            self.message_seq += 1;
            self.open_text = None;
            self.open_thinking = None;
        }
        for block in blocks {
            match block {
                ContentBlock::Text { text } => {
                    let key = self.take_open_block(false);
                    events.push(AgentEvent::TextComplete { key, text });
                }
                ContentBlock::Thinking { thinking } => {
                    let key = self.take_open_block(true);
                    events.push(AgentEvent::ThinkingComplete {
                        key,
                        text: thinking,
                    });
                }
                ContentBlock::ToolUse { id, name, input } => events.push(AgentEvent::ToolCall {
                    tool_use_id: id,
                    name,
                    input,
                }),
                ContentBlock::Other { .. } => {}
            }
        }
        events
    }

    /// Consume the open text/thinking block for a complete `assistant` block:
    /// returns its key while it is not finalized yet, otherwise `None` (the
    /// reducer then creates a separate finalized item).
    fn take_open_block(&mut self, thinking: bool) -> Option<String> {
        let open = if thinking {
            self.open_thinking.as_mut()
        } else {
            self.open_text.as_mut()
        };
        match open {
            Some(block) if !block.finalized => {
                block.finalized = true;
                Some(block.key.clone())
            }
            _ => None,
        }
    }

    fn can_use_tool_events(&mut self, request: PermissionRequest) -> Vec<AgentEvent> {
        if request.tool_name == "AskUserQuestion" {
            let questions = claude_question_prompts(&request.input);
            if !questions.is_empty() {
                let description = questions.first().map(|question| question.question.clone());
                return vec![AgentEvent::QuestionRequest {
                    request_id: request.request_id,
                    raw_id: None,
                    tool_name: request.tool_name,
                    input: request.input,
                    description,
                    tool_use_id: request.tool_use_id,
                    questions,
                    via_permission: false,
                    answer_as_message: false,
                }];
            }
        }
        vec![self.permission_event(request)]
    }

    fn permission_event(&self, request: PermissionRequest) -> AgentEvent {
        let PermissionRequest {
            request_id,
            tool_name,
            input,
            description,
            tool_use_id,
            permission_suggestions,
        } = request;
        AgentEvent::PermissionRequest {
            request_id,
            raw_id: None,
            tool_name,
            input,
            description,
            tool_use_id,
            options: Vec::new(),
            permission_suggestions,
        }
    }

    fn turn_finished(&mut self, result: TurnResult) -> TurnFinished {
        TurnFinished {
            subtype: result.subtype,
            is_error: result.is_error,
            result_text: result.result_text,
            session_id: result.session_id,
            total_cost_usd: result.total_cost_usd,
            num_turns: result.num_turns,
            duration_ms: result.duration_ms,
            usage: result.usage,
            context_window: result.context_window,
            context_tokens: self.last_context_tokens.take(),
        }
    }
}

impl SessionAdapter for ClaudeAdapter {
    fn parse_line(&mut self, line: &str) -> Vec<AgentEvent> {
        self.parse_event(protocol::parse_line(line))
    }
}

/// Models answered to `list_models`:
/// `{"response": {"models": [{"value": "...", "displayName": "...", "resolvedModel": "..."}]}}`.
fn models_from_control_response(success: bool, response: &Value) -> Vec<AgentEvent> {
    if !success {
        return Vec::new();
    }
    let Some(models) = response
        .get("response")
        .and_then(|inner| inner.get("models"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let raw: Vec<(&str, Option<String>, String)> = models
        .iter()
        .filter_map(|model| {
            let value = model.get("value").and_then(Value::as_str)?;
            let resolved = model
                .get("resolvedModel")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let name = model
                .get("displayName")
                .and_then(Value::as_str)
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .or_else(|| resolved.clone())
                .unwrap_or_else(|| value.to_owned());
            Some((value, resolved, name))
        })
        .collect();
    let default_resolved = raw
        .iter()
        .find(|(value, _, _)| *value == "default")
        .and_then(|(_, resolved, _)| resolved.clone());
    let mut models: Vec<ModelInfo> = raw
        .into_iter()
        .map(|(value, resolved, name)| ModelInfo {
            id: value.to_owned(),
            provider: None,
            name,
            resolved,
            context_window: None,
            credit_multiplier: None,
            reasoning_efforts: Vec::new(),
            default_effort: None,
            is_default: false,
        })
        .collect();
    if let Some(default_resolved) = default_resolved {
        if let Some(target) = models.iter_mut().find(|model| {
            model.id != "default"
                && (model.id == default_resolved
                    || model.resolved.as_deref() == Some(default_resolved.as_str()))
        }) {
            target.is_default = true;
        } else if let Some(default_row) = models.iter_mut().find(|model| model.id == "default") {
            default_row.is_default = true;
        }
    }
    if models.is_empty() {
        Vec::new()
    } else {
        vec![AgentEvent::ModelsListed { models }]
    }
}

/// Decode a raw JSON value (for transcript rows, which may lack the wrapper
/// shape of a stdout line).
pub fn parse_value_events(adapter: &mut ClaudeAdapter, value: &Value) -> Vec<AgentEvent> {
    adapter.parse_event(protocol::parse_value(value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::events::AgentEvent;

    #[test]
    fn stream_deltas_are_keyed_and_reconciled_by_the_assistant_frame() {
        let mut adapter = ClaudeAdapter::new();
        let mut events = Vec::new();
        for line in [
            r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"m1","model":"m"}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hel"}}}"#,
            r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"Hello!"}]}}"#,
        ] {
            events.extend(adapter.parse_line(line));
        }
        let starts: Vec<&String> = events
            .iter()
            .filter_map(|e| match e {
                AgentEvent::TextStart { key } => Some(key),
                _ => None,
            })
            .collect();
        assert_eq!(starts.len(), 1);
        assert!(events.iter().any(|e| matches!(
            e,
            AgentEvent::TextDelta { key, text } if key == starts[0] && text == "Hel"
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            AgentEvent::TextComplete { key: Some(key), text } if key == starts[0] && text == "Hello!"
        )));
    }

    #[test]
    fn ask_user_question_permission_becomes_question_request() {
        let mut adapter = ClaudeAdapter::new();
        let events = adapter.parse_line(
            r#"{"type":"control_request","request_id":"req-q","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","input":{"questions":[{"question":"Which framework?","header":"Framework","options":[{"label":"React","description":"UI library"},{"label":"Vue","description":"UI library"}],"multiSelect":true}]},"description":"Which framework?","tool_use_id":"toolu_q"}}"#,
        );
        let Some(AgentEvent::QuestionRequest {
            request_id,
            raw_id,
            tool_name,
            tool_use_id,
            description,
            questions,
            via_permission,
            ..
        }) = events.first()
        else {
            panic!("expected question request: {events:#?}");
        };
        assert_eq!(request_id, "req-q");
        assert!(raw_id.is_none());
        assert_eq!(tool_name, "AskUserQuestion");
        assert_eq!(tool_use_id.as_deref(), Some("toolu_q"));
        assert_eq!(description.as_deref(), Some("Which framework?"));
        assert!(!*via_permission);
        assert_eq!(questions.len(), 1);
        assert_eq!(questions[0].key, "Which framework?");
        assert_eq!(questions[0].question, "Which framework?");
        assert_eq!(questions[0].header.as_deref(), Some("Framework"));
        assert!(questions[0].multi_select);
        assert_eq!(
            questions[0]
                .options
                .iter()
                .map(|option| (option.option_id.as_str(), option.name.as_str()))
                .collect::<Vec<_>>(),
            [("React", "React"), ("Vue", "Vue")]
        );
        assert_eq!(
            questions[0].options[0].description.as_deref(),
            Some("UI library")
        );
    }

    #[test]
    fn init_separates_reported_skills_from_slash_commands() {
        let mut adapter = ClaudeAdapter::new();
        let events = adapter.parse_line(
            r#"{"type":"system","subtype":"init","session_id":"s1","model":"m","cwd":"/tmp","slash_commands":["review","deploy"],"skills":["deploy","ops"]}"#,
        );
        let commands = events
            .iter()
            .find_map(|event| match event {
                AgentEvent::SlashCommandsListed { commands } => Some(commands),
                _ => None,
            })
            .expect("command list");
        assert_eq!(
            commands
                .iter()
                .map(|command| (command.name.as_str(), command.kind))
                .collect::<Vec<_>>(),
            vec![
                ("review", SlashCommandKind::Command),
                ("deploy", SlashCommandKind::Skill),
                ("ops", SlashCommandKind::Skill),
            ]
        );
    }

    #[test]
    fn list_models_control_response_becomes_catalog() {
        let mut adapter = ClaudeAdapter::new();
        let events = adapter.parse_line(
            r#"{"type":"control_response","response":{"subtype":"success","request_id":"m1","response":{"models":[{"value":"default","resolvedModel":"claude-sonnet-4-5","displayName":"Default (recommended)"},{"value":"haiku","resolvedModel":"claude-haiku-4-5","displayName":"Haiku"}]}}}"#,
        );
        match events.as_slice() {
            [AgentEvent::ModelsListed { models }] => {
                assert_eq!(models.len(), 2);
                assert_eq!(models[0].id, "default");
                assert_eq!(models[0].name, "Default (recommended)");
                assert_eq!(models[0].resolved.as_deref(), Some("claude-sonnet-4-5"));
                assert!(models[0].is_default);
                assert_eq!(models[1].id, "haiku");
                assert!(!models[1].is_default);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn tool_use_block_only_emits_once_the_input_is_complete() {
        let mut adapter = ClaudeAdapter::new();
        let mut events = Vec::new();
        for line in [
            r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"m1"}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_1","name":"Write","input":{}}}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"file_path\":\"/x\"}"}}}"#,
            r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"tool_use","id":"toolu_1","name":"Write","input":{"file_path":"/x"}}]}}"#,
        ] {
            events.extend(adapter.parse_line(line));
        }
        let calls: Vec<&AgentEvent> = events
            .iter()
            .filter(|e| matches!(e, AgentEvent::ToolCall { .. }))
            .collect();
        assert_eq!(calls.len(), 1);
        assert!(matches!(
            calls[0],
            AgentEvent::ToolCall { tool_use_id, name, input }
                if tool_use_id == "toolu_1" && name == "Write" && input["file_path"] == "/x"
        ));
    }

    #[test]
    fn turn_context_uses_latest_assistant_usage_not_cumulative_result() {
        let mut adapter = ClaudeAdapter::new();
        let mut events = Vec::new();
        for line in [
            r#"{"type":"assistant","message":{"id":"m1","content":[{"type":"text","text":"a"}],"usage":{"input_tokens":100,"cache_read_input_tokens":900,"cache_creation_input_tokens":0,"output_tokens":10}}}"#,
            r#"{"type":"assistant","message":{"id":"m2","content":[{"type":"text","text":"b"}],"usage":{"input_tokens":20,"cache_read_input_tokens":1000,"cache_creation_input_tokens":50,"output_tokens":5}}}"#,
            r#"{"type":"result","subtype":"success","is_error":false,"result":"done","session_id":"s1","usage":{"input_tokens":120,"cache_read_input_tokens":1900,"cache_creation_input_tokens":0,"output_tokens":15}}"#,
        ] {
            events.extend(adapter.parse_line(line));
        }
        match events.last() {
            Some(AgentEvent::TurnFinished(info)) => {
                // Turn statistics keep the aggregate usage across tool calls.
                assert_eq!(info.usage.input_tokens, 120);
                assert_eq!(info.usage.cache_read_input_tokens, 1900);
                // Context size comes from the last main-agent assistant call.
                assert_eq!(info.context_tokens, Some(1075));
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
