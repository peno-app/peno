//! OpenCode provider quirks in ACP frames.
//!
//! OpenCode announces tool calls with `rawInput: {}` and streams the real
//! arguments in a following `tool_call_update`; permission requests may repeat
//! the call with an empty `rawInput` too. Child-session updates arrive on the
//! same ACP connection tagged with `_meta["opencode/child-session"]` and must
//! stay out of the parent timeline.

use super::super::parse::*;
use super::*;
use crate::agent::opencode::tools;

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct TurnUsage {
    pub used: Option<u64>,
    pub window: Option<u64>,
    pub cost_usd: Option<f64>,
}

pub(super) fn tool_fields(tool_call: &Value) -> (String, Value) {
    tools::tool_fields(tool_call)
}

fn terminal(status: Option<&str>) -> bool {
    matches!(status, Some("completed" | "failed"))
}

fn status_of(value: &Value) -> Option<&str> {
    value.get("status").and_then(Value::as_str)
}

fn raw_input(value: &Value) -> Value {
    let raw = value.get("rawInput").cloned().unwrap_or(Value::Null);
    if raw.is_object() {
        tools::normalize_input(raw)
    } else if raw.is_null() {
        serde_json::json!({})
    } else {
        tools::normalize_input(serde_json::json!({ "input": raw }))
    }
}

fn meaningful(raw: &Value) -> bool {
    !tools::is_empty_input(raw)
}

/// Overlay later update fields (status, populated rawInput, title, content)
/// onto the initial `tool_call` frame.
fn merge_tool_update(initial: &Value, update: &Value) -> Value {
    let mut merged = initial.clone();
    let Some(target) = merged.as_object_mut() else {
        return update.clone();
    };
    let Some(source) = update.as_object() else {
        return merged;
    };
    for (key, value) in source {
        if value.is_null() {
            continue;
        }
        if key == "rawInput" && !meaningful(&raw_input(update)) {
            continue;
        }
        target.insert(key.clone(), value.clone());
    }
    merged
}

impl AcpAdapter {
    /// Whether an update belongs to an OpenCode child (subagent) session.
    pub(super) fn is_child_session_update(params: &Value, update: &Value) -> bool {
        [update, params].iter().any(|value| {
            value
                .get("_meta")
                .and_then(Value::as_object)
                .and_then(|meta| meta.get("opencode/child-session"))
                .is_some_and(|session| !session.is_null())
        })
    }

    fn emit_opencode_tool_call(&mut self, value: &Value, tool_use_id: &str) -> AgentEvent {
        let (name, input) = self.tool_fields(value);
        self.tool_inputs
            .insert(tool_use_id.to_owned(), input.clone());
        self.block_epoch = self.block_epoch.wrapping_add(1);
        AgentEvent::ToolCall {
            tool_use_id: tool_use_id.to_owned(),
            name,
            input,
        }
    }

    fn opencode_tool_result(&self, update: &Value, tool_use_id: &str) -> AgentEvent {
        let normalized = self.normalized_update(update);
        AgentEvent::ToolResult {
            tool_use_id: tool_use_id.to_owned(),
            content: content_text(&normalized),
            images: content_images(&normalized),
            is_error: status_of(update) == Some("failed"),
        }
    }

    pub(super) fn opencode_tool_call(&mut self, update: &Value, tool_use_id: &str) -> Vec<AgentEvent> {
        let status = status_of(update);
        // OpenCode 2.x sends partial input (e.g. only `cwd`) on the initial
        // `tool_call` and the real arguments in a later `tool_call_update`, so
        // hold every non-terminal announcement until an update arrives.
        if !terminal(status) {
            self.pending_tools
                .insert(tool_use_id.to_owned(), update.clone());
            return Vec::new();
        }
        let mut events = vec![self.emit_opencode_tool_call(update, tool_use_id)];
        events.push(self.opencode_tool_result(update, tool_use_id));
        events
    }

    pub(super) fn opencode_tool_call_update(
        &mut self,
        update: &Value,
        tool_use_id: &str,
    ) -> Vec<AgentEvent> {
        let status = status_of(update);
        let update_input = raw_input(update);
        let has_input = meaningful(&update_input);
        let emitted = self.tool_inputs.contains_key(tool_use_id);
        if has_input {
            self.tool_inputs
                .insert(tool_use_id.to_owned(), update_input);
        }
        if let Some(initial) = self.pending_tools.remove(tool_use_id) {
            let merged = merge_tool_update(&initial, update);
            let ready = has_input || terminal(status);
            if !ready {
                self.pending_tools
                    .insert(tool_use_id.to_owned(), merged);
                return Vec::new();
            }
            let mut events = vec![self.emit_opencode_tool_call(&merged, tool_use_id)];
            if terminal(status) {
                events.push(self.opencode_tool_result(update, tool_use_id));
            }
            return events;
        }
        if !emitted && (has_input || terminal(status)) {
            let mut events = vec![self.emit_opencode_tool_call(update, tool_use_id)];
            if terminal(status) {
                events.push(self.opencode_tool_result(update, tool_use_id));
            }
            return events;
        }
        if terminal(status) {
            vec![self.opencode_tool_result(update, tool_use_id)]
        } else {
            Vec::new()
        }
    }

    /// Permission requests can repeat the tool call without `rawInput`
    /// (opencode#7370); fill it from the last input seen for this call id.
    pub(super) fn permission_tool_fields(
        &mut self,
        tool_call: &Value,
        tool_use_id: Option<&str>,
    ) -> (String, Value) {
        let (name, mut input) = self.tool_fields(tool_call);
        if !meaningful(&input)
            && let Some(cached) = tool_use_id.and_then(|id| self.tool_inputs.get(id))
        {
            input = cached.clone();
        }
        if !meaningful(&input)
            && let Some(pending) = tool_use_id.and_then(|id| self.pending_tools.get(id))
        {
            let merged = merge_tool_update(pending, tool_call);
            let (_, pending_input) = self.tool_fields(&merged);
            if meaningful(&pending_input) {
                input = pending_input;
            }
        }
        if meaningful(&input)
            && let Some(id) = tool_use_id
        {
            self.tool_inputs.insert(id.to_owned(), input.clone());
        }
        (name, input)
    }

    pub(super) fn opencode_usage_update(&mut self, update: &Value) {
        let mut usage = self.turn_usage.take().unwrap_or_default();
        if let Some(used) = update
            .get("used")
            .and_then(Value::as_u64)
            .filter(|used| *used > 0)
        {
            usage.used = Some(used);
        }
        if let Some(window) = update
            .get("size")
            .and_then(Value::as_u64)
            .filter(|size| *size > 0)
        {
            usage.window = Some(window);
        }
        if let Some(amount) = update
            .pointer("/cost/amount")
            .and_then(Value::as_f64)
        {
            usage.cost_usd = Some(amount);
        }
        self.turn_usage = Some(usage);
    }

    /// Usage snapshots from `usage_update` belong to the running turn for
    /// OpenCode and fx, which report the context size there.
    pub(super) fn records_turn_usage(&self) -> bool {
        matches!(self.flavor, AcpFlavor::OpenCode | AcpFlavor::Fx)
    }

    pub(super) fn take_turn_usage(&mut self) -> Option<TurnUsage> {
        if self.records_turn_usage() {
            self.turn_usage.take()
        } else {
            None
        }
    }
}
