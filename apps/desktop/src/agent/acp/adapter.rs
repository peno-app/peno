//! ACP stdout frames -> provider-neutral [`AgentEvent`]s.

use std::collections::HashSet;

use serde_json::Value;

use super::parse::*;
use super::protocol;
use crate::agent::events::{
    AgentEvent, ModelInfo, PermissionMode, PermissionOption, SlashCommand, TurnFinished, Usage,
};
use crate::agent::provider::SessionAdapter;
use crate::agent::reducer::NoticeTone;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcpFlavor {
    Qoder,
    CodeBuddy,
    Antigravity,
}

impl AcpFlavor {
    pub fn label(self) -> &'static str {
        match self {
            AcpFlavor::Qoder => "Qoder",
            AcpFlavor::CodeBuddy => "CodeBuddy",
            AcpFlavor::Antigravity => "Antigravity",
        }
    }

    fn login_hint(self) -> &'static str {
        match self {
            AcpFlavor::Qoder => "Run `qodercli login` in your terminal first",
            AcpFlavor::CodeBuddy => "Run `codebuddy` in your terminal and sign in first",
            AcpFlavor::Antigravity => "Run `agy login` in your terminal first",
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
    /// Session id requested through `session/load`; Qoder omits `sessionId`
    /// from the load response, so remember it to finish the handshake.
    resumed_session_id: Option<String>,
    started_text: HashSet<String>,
    started_thinking: HashSet<String>,
    /// Incremented whenever a tool call or a new turn separates assistant text
    /// blocks, so a provider reusing (or omitting) `messageId` cannot merge a
    /// final reply into the preamble that appeared before the tools.
    block_epoch: u64,
    /// Method id sent right after `initialize`; session open waits for its
    /// response instead of firing on `initialize`.
    auth_method: Option<String>,
    /// Provider dialect mapping raw ACP mode ids to neutral permission modes.
    from_agent_mode: Option<fn(&str) -> Option<PermissionMode>>,
}

impl AcpAdapter {
    pub fn new(flavor: AcpFlavor, resume: bool) -> Self {
        Self {
            flavor,
            loading_history: resume,
            resumed_session_id: None,
            started_text: HashSet::new(),
            started_thinking: HashSet::new(),
            block_epoch: 0,
            auth_method: None,
            from_agent_mode: None,
        }
    }

    /// Adapter for a process that resumes `resume` when present.
    pub fn for_resume(flavor: AcpFlavor, resume: Option<&str>) -> Self {
        let mut adapter = Self::new(flavor, resume.is_some());
        adapter.resumed_session_id = resume.map(str::to_owned);
        adapter
    }

    /// Provider sends `authenticate` after `initialize` and waits for it before
    /// opening the session (ACP servers that require credentials first).
    pub fn with_auth(mut self, method: &str) -> Self {
        self.auth_method = Some(method.to_owned());
        self
    }

    /// Map raw ACP permission-mode ids from the provider dialect into neutral
    /// modes. Without a mapping, mode metadata is ignored (Antigravity keeps
    /// its host-enforced Full access behavior).
    pub fn with_permission_modes(
        mut self,
        from_agent: fn(&str) -> Option<PermissionMode>,
    ) -> Self {
        self.from_agent_mode = Some(from_agent);
        self
    }

    fn permission_mode_events(&self, info: RawPermissionModes) -> Vec<AgentEvent> {
        let Some(from_agent) = self.from_agent_mode else {
            return Vec::new();
        };
        if info.config_id.is_none() && info.modes.is_empty() && info.current.is_none() {
            return Vec::new();
        }
        let mut modes = Vec::new();
        for option in &info.modes {
            if let Some(mode) = from_agent(&option.id) {
                if !modes.contains(&mode) {
                    modes.push(mode);
                }
            }
        }
        let current = info.current.as_deref().and_then(from_agent);
        vec![AgentEvent::PermissionModesListed {
            config_id: info.config_id,
            modes,
            current,
        }]
    }

    /// Provider-quirk tool extraction: Antigravity capitalizes raw command
    /// fields and uses the full command line as the title.
    fn tool_fields(&self, tool_call: &Value) -> (String, Value) {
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
    fn normalized_update<'a>(&self, update: &'a Value) -> std::borrow::Cow<'a, Value> {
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
        if let Some(code) = exit_code {
            if code != 0 {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&format!("Exit Code: {code}"));
            }
        }
        let mut clone = update.clone();
        if let Some(object) = clone.as_object_mut() {
            object.insert("rawOutput".to_owned(), Value::String(text));
        }
        Cow::Owned(clone)
    }

    fn handle_update(&mut self, params: &Value) -> Vec<AgentEvent> {
        let Some(update) = params.get("update") else {
            return Vec::new();
        };
        let Some(kind) = update.get("sessionUpdate").and_then(Value::as_str) else {
            return Vec::new();
        };
        // Command catalogs and the active mode are session metadata, not
        // replayed history; keep them even while session/load replays rows.
        if self.loading_history
            && kind != "available_commands_update"
            && kind != "current_mode_update"
        {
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
                let (name, input) = self.tool_fields(update);
                let normalized = self.normalized_update(update);
                self.block_epoch = self.block_epoch.wrapping_add(1);
                let mut events = vec![AgentEvent::ToolCall {
                    tool_use_id: tool_use_id.to_owned(),
                    name,
                    input,
                }];
                if status == "completed" || status == "failed" {
                    events.push(AgentEvent::ToolResult {
                        tool_use_id: tool_use_id.to_owned(),
                        content: content_text(&normalized),
                        images: content_images(&normalized),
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
                    let normalized = self.normalized_update(update);
                    self.block_epoch = self.block_epoch.wrapping_add(1);
                    vec![AgentEvent::ToolResult {
                        tool_use_id: tool_use_id.to_owned(),
                        content: content_text(&normalized),
                        images: content_images(&normalized),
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
            "current_mode_update" => {
                let Some(from_agent) = self.from_agent_mode else {
                    return Vec::new();
                };
                let Some(raw) = update
                    .get("currentModeId")
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty())
                else {
                    return Vec::new();
                };
                vec![AgentEvent::PermissionModeChanged {
                    mode: from_agent(raw),
                }]
            }
            "config_option_update" => {
                let Some(options) = update.get("configOptions").and_then(Value::as_array) else {
                    return Vec::new();
                };
                let mut events = Vec::new();
                let mut models = models_from_config_options(options);
                if self.flavor == AcpFlavor::Antigravity {
                    models.retain(|model| !is_antigravity_placeholder(&model.id));
                }
                if !models.is_empty() {
                    events.push(AgentEvent::ModelsListed { models });
                }
                events.push(effort_event_from_config(options));
                if let Some(info) = permission_modes_from_config_update(options) {
                    events.extend(self.permission_mode_events(info));
                }
                if let Some(model) = current_model_from_config(options) {
                    if !(self.flavor == AcpFlavor::Antigravity
                        && is_antigravity_placeholder(&model))
                    {
                        events.push(AgentEvent::SessionStarted {
                            session_id: None,
                            model: Some(model),
                            cwd: None,
                        });
                    }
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
        let (tool_name, input) = self.tool_fields(&tool_call);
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
            if id.starts_with(protocol::SET_PERMISSION_MODE_ID_PREFIX) {
                return vec![AgentEvent::PermissionModeRequestFailed {
                    request_id: id,
                    message: format!("{}: {formatted}", self.flavor.label()),
                    busy: protocol::is_permission_mode_busy(&message),
                }];
            }
            if id.starts_with(protocol::SET_MODEL_ID_PREFIX)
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
                    AgentEvent::ModelsListed { models: Vec::new() },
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
            if id == protocol::AUTH_ID {
                return vec![
                    AgentEvent::Notice {
                        text: format!("{}: {formatted}", self.flavor.label()),
                        tone: NoticeTone::Warning,
                    },
                    AgentEvent::ProviderReady,
                ];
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
        if id.starts_with(protocol::SET_PERMISSION_MODE_ID_PREFIX) {
            let mut events = Vec::new();
            if let Some(info) = permission_modes_from_result(&result) {
                events.extend(self.permission_mode_events(info));
            }
            if let Some(mode) = result
                .get("modeId")
                .and_then(Value::as_str)
                .and_then(|raw| self.from_agent_mode.and_then(|from_agent| from_agent(raw)))
            {
                events.push(AgentEvent::PermissionModeChanged { mode: Some(mode) });
            }
            events.push(AgentEvent::PermissionModeRequestSucceeded { request_id: id });
            return events;
        }
        if id == protocol::AUTH_ID {
            return vec![AgentEvent::ProviderReady];
        }
        if id == protocol::INIT_ID {
            if self.auth_method.is_some() {
                return Vec::new();
            }
            return vec![AgentEvent::ProviderReady];
        }
        if id == protocol::SESSION_NEW_ID || id == protocol::SESSION_LOAD_ID {
            self.loading_history = false;
            let mut events = Vec::new();
            let session_id = result
                .get("sessionId")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| {
                    (id == protocol::SESSION_LOAD_ID)
                        .then(|| self.resumed_session_id.clone())
                        .flatten()
                });
            let model = result
                .get("configOptions")
                .and_then(Value::as_array)
                .and_then(|options| current_model_from_config(options))
                .or_else(|| {
                    result
                        .get("currentModelId")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .filter(|model| {
                    self.flavor != AcpFlavor::Antigravity
                        || !is_antigravity_placeholder(model)
                });
            let models = if self.flavor == AcpFlavor::Antigravity {
                antigravity_models_from_result(&result)
            } else {
                models_from_result(&result)
            };
            if !models.is_empty() {
                events.push(AgentEvent::ModelsListed { models });
            }
            if let Some(options) = result.get("configOptions").and_then(Value::as_array) {
                events.push(effort_event_from_config(options));
            }
            if let Some(info) = permission_modes_from_result(&result) {
                events.extend(self.permission_mode_events(info));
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

fn is_antigravity_placeholder(model_id: &str) -> bool {
    model_id.trim().starts_with("MODEL_PLACEHOLDER_")
}

/// Real `agy acp` returns family models in `configOptions` beside a
/// `thought_level` option, while `models.availableModels` may list leveled
/// variants (`gemini-4-neon-high`). Prefer the config options so the picker
/// offers families and lets the thinking selector pick the level.
fn antigravity_models_from_result(result: &Value) -> Vec<ModelInfo> {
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

fn antigravity_command_input(input: Value) -> Value {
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
    if let Some(cwd) = text(&["Cwd", "WorkingDirectory", "working_dir", "workingDir", "cwd"]) {
        out.insert("cwd".to_owned(), Value::String(cwd));
    }
    Value::Object(out)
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
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::ModelsListed { models }
                if models.iter().any(|model| model.id == "fast" && model.is_default)
        )));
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
    fn maps_qoder_permission_modes_from_session_and_current_mode_updates() {
        let mut adapter = AcpAdapter::new(AcpFlavor::Qoder, false)
            .with_permission_modes(crate::agent::qoder::permission_mode_from_agent);
        let events = parse_all(
            &mut adapter,
            &[
                r#"{"jsonrpc":"2.0","id":"acp-session-new","result":{"sessionId":"sid-1","modes":{"availableModes":[{"id":"default","name":"Default"},{"id":"acceptEdits","name":"Accept Edits"},{"id":"auto","name":"Auto"},{"id":"dontAsk","name":"Don't Ask"},{"id":"yolo","name":"Bypass Permissions"}],"currentModeId":"default"},"configOptions":[{"type":"select","id":"mode","name":"Mode","category":"mode","currentValue":"default","options":[{"value":"default","name":"Default"},{"value":"acceptEdits","name":"Accept Edits"},{"value":"auto","name":"Auto"},{"value":"dontAsk","name":"Don't Ask"},{"value":"yolo","name":"Bypass Permissions"}]}]}}"#,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"current_mode_update","currentModeId":"yolo"}}}"#,
            ],
        );
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::PermissionModesListed { config_id, modes, current }
                if config_id.as_deref() == Some("mode")
                    && modes == &vec![
                        PermissionMode::Ask,
                        PermissionMode::AcceptEdits,
                        PermissionMode::Auto,
                        PermissionMode::FullAccess,
                    ]
                    && *current == Some(PermissionMode::Ask)
        )), "{events:#?}");
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::PermissionModeChanged { mode: Some(PermissionMode::FullAccess) }
        )), "{events:#?}");
    }

    #[test]
    fn maps_codebuddy_permission_modes_and_mode_request_outcomes() {
        let mut adapter = AcpAdapter::new(AcpFlavor::CodeBuddy, false)
            .with_permission_modes(crate::agent::codebuddy::permission_mode_from_agent);
        let events = parse_all(
            &mut adapter,
            &[
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"config_option_update","configOptions":[{"type":"select","id":"mode","name":"Permission Mode","category":"mode","currentValue":"auto","options":[{"value":"default","name":"Always Ask"},{"value":"acceptEdits","name":"Accept Edits"},{"value":"auto","name":"Auto"},{"value":"dontAsk","name":"Don't Ask"},{"value":"bypassPermissions","name":"Bypass Permissions"},{"value":"fullAccess","name":"Full Access"}]}]}}}"#,
                r#"{"jsonrpc":"2.0","id":"acp-set-permission-mode-1","result":{"configOptions":[{"type":"select","id":"mode","category":"mode","currentValue":"fullAccess","options":[{"value":"fullAccess","name":"Full Access"}]}]}}"#,
                r#"{"jsonrpc":"2.0","id":"acp-set-permission-mode-2","error":{"code":-32000,"message":"Session is busy while a turn is running"}}"#,
            ],
        );
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::PermissionModesListed { config_id, modes, current }
                if config_id.as_deref() == Some("mode")
                    && modes == &vec![
                        PermissionMode::Ask,
                        PermissionMode::AcceptEdits,
                        PermissionMode::Auto,
                        PermissionMode::FullAccess,
                    ]
                    && *current == Some(PermissionMode::Auto)
        )), "{events:#?}");
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::PermissionModeRequestSucceeded { request_id }
                if request_id == "acp-set-permission-mode-1"
        )), "{events:#?}");
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::PermissionModeRequestFailed { request_id, busy: true, .. }
                if request_id == "acp-set-permission-mode-2"
        )), "{events:#?}");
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
    fn auth_waits_for_authenticate_response_before_session_open() {
        let mut adapter = AcpAdapter::new(AcpFlavor::Antigravity, false).with_auth("gemini-api-key");
        let init = adapter.parse_line(r#"{"jsonrpc":"2.0","id":"acp-init","result":{"protocolVersion":1}}"#);
        assert!(init.is_empty(), "{init:#?}");
        let ready = adapter.parse_line(r#"{"jsonrpc":"2.0","id":"acp-authenticate","result":{}}"#);
        assert!(matches!(ready.as_slice(), [AgentEvent::ProviderReady]), "{ready:#?}");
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

    #[test]
    fn antigravity_decodes_models_thinking_level_and_command_tools() {
        let mut adapter = AcpAdapter::new(AcpFlavor::Antigravity, false);
        let events = parse_all(
            &mut adapter,
            &[
                r#"{"jsonrpc":"2.0","id":"acp-session-new","result":{"sessionId":"sid-agy","configOptions":[{"type":"select","id":"model","name":"Model","category":"model","currentValue":"fake-agy-one","options":[{"value":"fake-agy-one","name":"Fake Agy One"},{"value":"fake-agy-two","name":"Fake Agy Two"}]},{"type":"select","id":"thinking_level","name":"Thinking Level","category":"thought_level","currentValue":"medium","options":[{"value":"low","name":"Low"},{"value":"medium","name":"Medium"},{"value":"high","name":"High"}]}]}}"#,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c1","status":"pending","title":"echo hi","kind":"execute","rawInput":{"CommandLine":"echo hi","Cwd":"/tmp"}}}}"#,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"completed","rawOutput":{"combinedOutput":"hi\n","exitCode":0}}}}"#,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call","toolCallId":"c2","status":"pending","title":"ls","kind":"execute","rawInput":{"command":"ls"}}}}"#,
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"tool_call_update","toolCallId":"c2","status":"failed","rawOutput":{"combinedOutput":"boom","exitCode":2}}}}"#,
            ],
        );
        assert!(events.iter().any(|event| matches!(event, AgentEvent::ModelsListed { models } if models.len() == 2)), "{events:#?}");
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::ReasoningEffortsListed { config_id, options, selected, .. }
                if config_id.as_deref() == Some("thinking_level")
                    && options.len() == 3
                    && selected.as_deref() == Some("medium")
        )), "{events:#?}");
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::SessionStarted { session_id: Some(id), model: Some(model), .. }
                if id == "sid-agy" && model == "fake-agy-one"
        )), "{events:#?}");
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::ToolCall { tool_use_id, name, input }
                if tool_use_id == "c1"
                    && name == "execute"
                    && input == &serde_json::json!({"command":"echo hi","cwd":"/tmp"})
        )), "{events:#?}");
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::ToolResult { tool_use_id, content, is_error, .. }
                if tool_use_id == "c1" && content == "hi\n" && !is_error
        )), "{events:#?}");
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::ToolResult { tool_use_id, content, is_error, .. }
                if tool_use_id == "c2" && content.contains("boom") && content.contains("Exit Code: 2") && *is_error
        )), "{events:#?}");
    }

    #[test]
    fn antigravity_auth_error_adds_login_hint() {
        let mut adapter = AcpAdapter::new(AcpFlavor::Antigravity, false);
        let events = parse_all(
            &mut adapter,
            &[r#"{"jsonrpc":"2.0","id":"acp-session-new","error":{"code":-32000,"message":"Authentication required"}}"#],
        );
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::Notice { text, .. } if text.contains("Antigravity") && text.contains("agy login")
        )), "{events:#?}");
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::TurnFinished(finished) if finished.is_error
        )), "{events:#?}");
    }

    #[test]
    fn resumed_session_load_without_session_id_still_starts_session() {
        let mut adapter = AcpAdapter::for_resume(AcpFlavor::Qoder, Some("sid-resumed"));
        let events = parse_all(
            &mut adapter,
            &[
                r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"sid-resumed","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"old"}}}}"#,
                r#"{"jsonrpc":"2.0","id":"acp-session-load","result":{"modes":{},"models":{"availableModels":[],"currentModelId":"efficient"},"configOptions":[{"type":"select","id":"model","category":"model","currentValue":"efficient","options":[{"value":"efficient","name":"Efficient"}]}]}}"#,
            ],
        );
        assert!(
            events.iter().all(|event| !matches!(event, AgentEvent::TextDelta { .. })),
            "replayed text must stay ignored: {events:#?}"
        );
        assert!(
            events.iter().any(|event| matches!(
                event,
                AgentEvent::SessionStarted { session_id: Some(id), .. } if id == "sid-resumed"
            )),
            "session must become ready with the resumed id: {events:#?}"
        );
    }
}
