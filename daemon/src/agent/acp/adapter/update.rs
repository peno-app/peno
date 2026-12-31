//! ACP `session/update` frame decoding.

use super::super::parse::*;
use super::antigravity::is_antigravity_placeholder;
use super::*;
use crate::agent::events::{AgentEvent, SlashCommand, SlashCommandKind};
use serde_json::Value;

impl AcpAdapter {
    pub(super) fn handle_update(&mut self, params: &Value) -> Vec<AgentEvent> {
        let Some(update) = params.get("update") else {
            return Vec::new();
        };
        let Some(kind) = update.get("sessionUpdate").and_then(Value::as_str) else {
            return Vec::new();
        };
        if self.flavor == AcpFlavor::OpenCode && Self::is_child_session_update(params, update) {
            return Vec::new();
        }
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
                if self.flavor == AcpFlavor::OpenCode {
                    return self.opencode_tool_call(update, tool_use_id);
                }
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
                let mut events = self.finish_open_blocks();
                events.push(AgentEvent::ToolCall {
                    tool_use_id: tool_use_id.to_owned(),
                    name,
                    input,
                });
                if status == "completed" || status == "failed" {
                    let (content, images) = tool_result_parts(&normalized);
                    events.push(AgentEvent::ToolResult {
                        tool_use_id: tool_use_id.to_owned(),
                        content,
                        images,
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
                if self.flavor == AcpFlavor::OpenCode {
                    return self.opencode_tool_call_update(update, tool_use_id);
                }
                let status = update.get("status").and_then(Value::as_str).unwrap_or("");
                if status == "completed" || status == "failed" {
                    let normalized = self.normalized_update(update);
                    self.block_epoch = self.block_epoch.wrapping_add(1);
                    let mut events = self.finish_open_blocks();
                    let (content, images) = tool_result_parts(&normalized);
                    events.push(AgentEvent::ToolResult {
                        tool_use_id: tool_use_id.to_owned(),
                        content,
                        images,
                        is_error: status == "failed",
                    });
                    events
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
                                    kind: SlashCommandKind::Command,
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
            "usage_update" => {
                if let Some(size) = update
                    .get("size")
                    .and_then(Value::as_u64)
                    .filter(|size| *size > 0)
                {
                    self.context_window = Some(size);
                }
                self.record_usage_update(update);
                Vec::new()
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
                self.normalize_model_names(&mut models);
                if !models.is_empty() {
                    events.push(AgentEvent::ModelsListed { models });
                }
                events.push(effort_event_from_config(options));
                if let Some(info) = permission_modes_from_config_update(options) {
                    events.extend(self.permission_mode_events(info));
                }
                if let Some(model) = current_model_from_config(options)
                    && !(self.flavor == AcpFlavor::Antigravity
                        && is_antigravity_placeholder(&model))
                {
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
        if assistant {
            let mut events = self.finish_open_thinking();
            if self
                .open_text
                .as_ref()
                .is_some_and(|block| block.key != key)
            {
                events.extend(self.finish_open_text());
            }
            if let Some(block) = self.open_text.as_mut() {
                block.text.push_str(&text);
                events.push(AgentEvent::TextDelta { key, text });
            } else {
                self.open_text = Some(OpenBlock {
                    key: key.clone(),
                    text: text.clone(),
                });
                events.push(AgentEvent::TextStart { key: key.clone() });
                events.push(AgentEvent::TextDelta { key, text });
            }
            events
        } else {
            let mut events = self.finish_open_text();
            if self
                .open_thinking
                .as_ref()
                .is_some_and(|block| block.key != key)
            {
                events.extend(self.finish_open_thinking());
            }
            if let Some(block) = self.open_thinking.as_mut() {
                block.text.push_str(&text);
                events.push(AgentEvent::ThinkingDelta { key, text });
            } else {
                self.open_thinking = Some(OpenBlock {
                    key: key.clone(),
                    text: text.clone(),
                });
                events.push(AgentEvent::ThinkingStart { key: key.clone() });
                events.push(AgentEvent::ThinkingDelta { key, text });
            }
            events
        }
    }

    pub(super) fn finish_open_blocks(&mut self) -> Vec<AgentEvent> {
        let mut events = self.finish_open_thinking();
        events.extend(self.finish_open_text());
        events
    }

    fn finish_open_text(&mut self) -> Vec<AgentEvent> {
        let Some(block) = self.open_text.take() else {
            return Vec::new();
        };
        vec![AgentEvent::TextComplete {
            key: Some(block.key),
            text: block.text,
        }]
    }

    fn finish_open_thinking(&mut self) -> Vec<AgentEvent> {
        let Some(block) = self.open_thinking.take() else {
            return Vec::new();
        };
        vec![AgentEvent::ThinkingComplete {
            key: Some(block.key),
            text: block.text,
        }]
    }
}
