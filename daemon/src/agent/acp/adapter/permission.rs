//! ACP permission requests and permission-mode metadata.

use super::super::parse::RawPermissionModes;
use super::*;
use crate::agent::events::{AgentEvent, PermissionOption};
use serde_json::Value;

impl AcpAdapter {
    pub(super) fn permission_mode_events(&self, info: RawPermissionModes) -> Vec<AgentEvent> {
        let Some(from_agent) = self.from_agent_mode else {
            return Vec::new();
        };
        if info.config_id.is_none() && info.modes.is_empty() && info.current.is_none() {
            return Vec::new();
        }
        let mut modes = Vec::new();
        for option in &info.modes {
            if let Some(mode) = from_agent(&option.id)
                && !modes.contains(&mode)
            {
                modes.push(mode);
            }
        }
        let current = info.current.as_deref().and_then(from_agent);
        vec![AgentEvent::PermissionModesListed {
            config_id: info.config_id,
            modes,
            current,
        }]
    }

    pub(super) fn handle_permission_request(&mut self, value: &Value) -> Vec<AgentEvent> {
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
                            description: option
                                .get("description")
                                .and_then(Value::as_str)
                                .filter(|description| !description.is_empty())
                                .map(str::to_owned),
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let tool_call = params.get("toolCall").cloned().unwrap_or(Value::Null);
        let description = tool_call
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let tool_use_id = tool_call
            .get("toolCallId")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let (tool_name, input) = if self.flavor == AcpFlavor::OpenCode {
            self.permission_tool_fields(&tool_call, tool_use_id.as_deref())
        } else {
            self.tool_fields(&tool_call)
        };
        if self.flavor == AcpFlavor::CodeBuddy
            && let Some(events) = self.codebuddy_permission_question(
                request_id.clone(),
                raw_id.clone(),
                tool_name.clone(),
                input.clone(),
                description.clone(),
                tool_use_id.clone(),
            )
        {
            return events;
        }
        self.block_epoch = self.block_epoch.wrapping_add(1);
        let mut events = self.finish_open_blocks();
        events.push(AgentEvent::PermissionRequest {
            request_id,
            raw_id: Some(raw_id),
            tool_name,
            input,
            description,
            tool_use_id,
            options,
            permission_suggestions: Vec::new(),
        });
        events
    }
}
