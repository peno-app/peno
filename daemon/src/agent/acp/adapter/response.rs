//! ACP JSON-RPC response and error handling.

use super::super::parse::*;
use super::antigravity::{antigravity_models_from_result, is_antigravity_placeholder};
use super::*;
use crate::agent::events::{AgentEvent, TurnFinished, Usage};
use crate::agent::reducer::NoticeTone;
use serde_json::Value;

impl AcpAdapter {
    pub(super) fn config_options_events(&self, options: &[Value]) -> Vec<AgentEvent> {
        let mut events = Vec::new();
        let mut models = models_from_config_options(options);
        self.normalize_model_names(&mut models);
        if !models.is_empty() {
            events.push(AgentEvent::ModelsListed { models });
        }
        events.push(effort_event_from_config(options));
        if let Some(info) = permission_modes_from_config_update(options) {
            events.extend(self.permission_mode_events(info));
        }
        if let Some(model) = current_model_from_config(options) {
            events.push(AgentEvent::SessionStarted {
                session_id: None,
                model: Some(model),
                cwd: None,
            });
        }
        events
    }

    pub(super) fn handle_response(&mut self, value: &Value) -> Vec<AgentEvent> {
        let id = value
            .get("id")
            .map(|id| match id {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .unwrap_or_default();
        if id.starts_with(protocol::STEER_ID_PREFIX) {
            return vec![steer_settled(value)];
        }
        if let Some(error) = value.get("error") {
            let message = error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("ACP request failed")
                .to_owned();
            let formatted = if self.flavor.is_auth_error(&message) {
                format!("{message}（{}）", self.flavor.login_hint())
            } else {
                self.flavor.error_text(&message)
            };
            if id.starts_with(protocol::SET_PERMISSION_MODE_ID_PREFIX) {
                return vec![AgentEvent::PermissionModeRequestFailed {
                    request_id: id,
                    message: format!("{}: {formatted}", self.flavor.label()),
                    busy: protocol::is_permission_mode_busy(&message),
                }];
            }
            if id.starts_with(protocol::SET_MODEL_ID_PREFIX)
                && self.flavor == AcpFlavor::CommandCode
            {
                return vec![AgentEvent::ModelSwitchSettled {
                    error: Some(formatted),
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
                || id.starts_with(protocol::SESSION_RESUME_ID)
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
                        context_tokens: None,
                    }),
                ];
            }
            if id.starts_with(protocol::PROMPT_ID_PREFIX) {
                let mut events = self.finish_open_blocks();
                self.block_epoch = self.block_epoch.wrapping_add(1);
                let _ = self.take_turn_usage();
                events.push(AgentEvent::TurnFinished(TurnFinished {
                    subtype: "error".to_owned(),
                    is_error: true,
                    result_text: formatted,
                    session_id: None,
                    total_cost_usd: None,
                    num_turns: None,
                    duration_ms: None,
                    usage: Usage::default(),
                    context_window: None,
                    context_tokens: None,
                }));
                return events;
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
        if id.starts_with(protocol::SET_MODEL_ID_PREFIX) && self.flavor == AcpFlavor::CommandCode {
            return vec![AgentEvent::ModelSwitchSettled { error: None }];
        }
        if (id.starts_with(protocol::SET_MODEL_ID_PREFIX)
            || id.starts_with(protocol::SET_CONFIG_ID_PREFIX))
            && let Some(options) = result.get("configOptions").and_then(Value::as_array)
        {
            return self.config_options_events(options);
        }
        if id == protocol::SESSION_NEW_ID
            || id == protocol::SESSION_LOAD_ID
            || id == protocol::SESSION_RESUME_ID
        {
            self.loading_history = false;
            let mut events = Vec::new();
            let session_id = result
                .get("sessionId")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| {
                    (id == protocol::SESSION_LOAD_ID || id == protocol::SESSION_RESUME_ID)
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
                    self.flavor != AcpFlavor::Antigravity || !is_antigravity_placeholder(model)
                });
            let mut models = if self.flavor == AcpFlavor::Antigravity {
                antigravity_models_from_result(&result)
            } else {
                models_from_result(&result)
            };
            self.normalize_model_names(&mut models);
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
            let mut events = self.finish_open_blocks();
            self.block_epoch = self.block_epoch.wrapping_add(1);
            let stop_reason = result
                .get("stopReason")
                .and_then(Value::as_str)
                .unwrap_or("end_turn");
            let cancelled = stop_reason == "cancelled";
            let mut usage = parse_usage(result.get("usage"));
            if self.flavor.input_includes_cached_tokens() {
                let cached = usage
                    .cache_read_input_tokens
                    .saturating_add(usage.cache_creation_input_tokens);
                usage.input_tokens = usage.input_tokens.saturating_sub(cached);
            }
            let turn_usage = self.take_turn_usage();
            events.push(AgentEvent::TurnFinished(TurnFinished {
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
                total_cost_usd: turn_usage.and_then(|usage| usage.cost_usd),
                num_turns: None,
                duration_ms: None,
                usage,
                context_window: turn_usage
                    .and_then(|usage| usage.window)
                    .or(self.context_window),
                context_tokens: turn_usage.and_then(|usage| usage.used),
            }));
            return events;
        }
        Vec::new()
    }
}

/// CodeBuddy answers `session/steer` with `{steered}`, plus a `reason` when the
/// turn no longer accepts input. CLIs without the method report it only in
/// `error.data.details`.
fn steer_settled(value: &Value) -> AgentEvent {
    let accepted = value.pointer("/result/steered").and_then(Value::as_bool) == Some(true);
    let error = value.get("error").map(|error| {
        let unknown_method = error.get("code").and_then(Value::as_i64) == Some(-32601)
            || error
                .pointer("/data/details")
                .and_then(Value::as_str)
                .is_some_and(|details| details.starts_with("Method not found"));
        if unknown_method {
            "session/steer is not supported".to_owned()
        } else {
            error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("CodeBuddy refused to steer the active turn")
                .to_owned()
        }
    });
    AgentEvent::SteerSettled { accepted, error }
}
