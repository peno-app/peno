//! Codex app-server JSON-RPC frames -> provider-neutral [`AgentEvent`]s.
//!
//! Speaks the `codex app-server` protocol over stdio JSONL: JSON-RPC
//! requests/responses for `thread/start`, `turn/start`, `model/list` and
//! `turn/interrupt`; server notifications `item/started`, `item/completed`,
//! `item/agentMessage/delta`, `item/reasoning/*`, `turn/started`,
//! `turn/completed`; and server requests for command / file-change approvals.

use std::collections::HashSet;

use serde_json::Value;

use crate::agent::events::{
    AgentEvent, ModelInfo, PermissionOption, QuestionPrompt, ToolImage, TurnFinished, Usage,
    tool_images_of,
};
use crate::agent::provider::SessionAdapter;
use crate::agent::reducer::NoticeTone;

#[derive(Debug, Default)]
pub struct CodexAdapter {
    started_text: HashSet<String>,
    started_thinking: HashSet<String>,
    /// Agent messages carrying async `request_user_input_async` questions.
    async_questions: HashSet<String>,
    /// Current turn id, when a turn is running.
    turn_id: Option<String>,
}

fn codex_question_prompts(params: &Value) -> Vec<QuestionPrompt> {
    let Some(list) = params.get("questions").and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .enumerate()
        .filter_map(|(index, item)| {
            let question = item
                .get("question")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|question| !question.is_empty())?
                .to_owned();
            let key = item
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| index.to_string());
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
                key,
                question,
                header,
                options,
                multi_select,
            })
        })
        .collect()
}

fn codex_async_question_prompts(item: &Value) -> Vec<QuestionPrompt> {
    let Some(list) = item.get("questions").and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|entry| {
            let title = entry
                .get("title")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|title| !title.is_empty())?
                .to_owned();
            let options: Vec<PermissionOption> = entry
                .get("options")
                .and_then(Value::as_array)
                .map(|options| {
                    options
                        .iter()
                        .filter_map(|option| {
                            let label = option.as_str()?.trim();
                            (!label.is_empty()).then(|| PermissionOption {
                                option_id: label.to_owned(),
                                name: label.to_owned(),
                                kind: "allow_once".to_owned(),
                                description: None,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            if options.is_empty() {
                return None;
            }
            Some(QuestionPrompt {
                key: title.clone(),
                question: title,
                header: None,
                options,
                multi_select: false,
            })
        })
        .collect()
}

impl CodexAdapter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Decode one stdout line of `codex app-server`.
    pub fn parse_value(&mut self, value: &Value) -> Vec<AgentEvent> {
        // JSON-RPC response: has an id and no method.
        if value.get("method").is_none() && value.get("id").is_some() {
            return self.parse_response(value);
        }
        // Server request: has both an id and a method.
        if let Some(method) = value.get("method").and_then(Value::as_str) {
            let id = value.get("id");
            let params = value.get("params").cloned().unwrap_or(Value::Null);
            if id.is_some() {
                return self.parse_server_request(method, id, &params);
            }
            return self.parse_notification(method, &params);
        }
        Vec::new()
    }

    fn parse_response(&mut self, value: &Value) -> Vec<AgentEvent> {
        let id = value.get("id").and_then(Value::as_str).unwrap_or("");
        if id.starts_with("steer") {
            if let Some(error) = value.get("error") {
                let message = error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("Codex refused to steer the active turn")
                    .to_owned();
                return vec![AgentEvent::SteerSettled {
                    accepted: false,
                    error: Some(message),
                }];
            }
            return vec![AgentEvent::SteerSettled {
                accepted: true,
                error: None,
            }];
        }
        if id.starts_with("settings-update") {
            if let Some(error) = value.get("error") {
                let message = error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("Codex refused the permission mode change")
                    .to_owned();
                return vec![AgentEvent::PermissionModeRequestFailed {
                    request_id: id.to_owned(),
                    message: format!("Codex: {message}"),
                    busy: false,
                }];
            }
            return vec![AgentEvent::PermissionModeRequestSucceeded {
                request_id: id.to_owned(),
            }];
        }
        if let Some(error) = value.get("error") {
            let message = error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Codex request failed")
                .to_owned();
            if id.starts_with("model-list") {
                return vec![AgentEvent::Notice {
                    text: format!("Codex: {message}"),
                    tone: NoticeTone::Warning,
                }];
            }
            self.turn_id = None;
            return vec![AgentEvent::TurnFinished(TurnFinished {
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
            })];
        }
        let Some(result) = value.get("result") else {
            return Vec::new();
        };
        if id.starts_with("model-list") {
            return models_from_result(result).into_iter().collect();
        }
        if id.starts_with("thread") {
            return thread_started(result).into_iter().collect();
        }
        if id.starts_with("turn")
            && let Some(turn_id) = turn_id_of(result)
        {
            self.turn_id = Some(turn_id.clone());
            return vec![AgentEvent::TurnStarted { turn_id }];
        }
        Vec::new()
    }

    fn parse_server_request(
        &mut self,
        method: &str,
        id: Option<&Value>,
        params: &Value,
    ) -> Vec<AgentEvent> {
        let Some(raw_id) = id.cloned() else {
            return Vec::new();
        };
        let request_id = jsonrpc_id_string(&raw_id);
        let tool_use_id = params
            .get("itemId")
            .and_then(Value::as_str)
            .map(str::to_owned);
        match method {
            "item/commandExecution/requestApproval" => {
                let command = params
                    .get("command")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                let description = command.clone().or_else(|| {
                    params
                        .get("reason")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                });
                vec![AgentEvent::PermissionRequest {
                    request_id,
                    raw_id: Some(raw_id),
                    tool_name: "shell".to_owned(),
                    input: params.clone(),
                    description,
                    tool_use_id,
                    options: Vec::new(),
                    permission_suggestions: Vec::new(),
                }]
            }
            "item/fileChange/requestApproval" => {
                let description = params
                    .get("reason")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .or_else(|| Some("Approve file changes".to_owned()));
                vec![AgentEvent::PermissionRequest {
                    request_id,
                    raw_id: Some(raw_id),
                    tool_name: "apply_patch".to_owned(),
                    input: params.clone(),
                    description,
                    tool_use_id,
                    options: Vec::new(),
                    permission_suggestions: Vec::new(),
                }]
            }
            "item/tool/requestUserInput" | "tool/requestUserInput" => {
                let questions = codex_question_prompts(params);
                if questions.is_empty() {
                    return Vec::new();
                }
                let description = questions.first().map(|question| question.question.clone());
                vec![AgentEvent::QuestionRequest {
                    request_id,
                    raw_id: Some(raw_id),
                    tool_name: "request_user_input".to_owned(),
                    input: params.clone(),
                    description,
                    tool_use_id,
                    questions,
                    via_permission: false,
                    answer_as_message: false,
                }]
            }
            _ => Vec::new(),
        }
    }

    fn parse_notification(&mut self, method: &str, params: &Value) -> Vec<AgentEvent> {
        match method {
            "item/started" => {
                let Some(item) = params.get("item") else {
                    return Vec::new();
                };
                self.item_started(item)
            }
            "item/completed" => {
                let Some(item) = params.get("item") else {
                    return Vec::new();
                };
                self.item_completed(item)
            }
            "item/agentMessage/delta" => {
                let Some(item_id) = params.get("itemId").and_then(Value::as_str) else {
                    return Vec::new();
                };
                if self.async_questions.contains(item_id) {
                    return Vec::new();
                }
                let delta = params.get("delta").and_then(Value::as_str).unwrap_or("");
                if delta.is_empty() {
                    return Vec::new();
                }
                let mut events = Vec::new();
                if self.started_text.insert(item_id.to_owned()) {
                    events.push(AgentEvent::TextStart {
                        key: text_key(item_id),
                    });
                }
                events.push(AgentEvent::TextDelta {
                    key: text_key(item_id),
                    text: delta.to_owned(),
                });
                events
            }
            "item/reasoning/summaryTextDelta" | "item/reasoning/textDelta" => {
                let Some(item_id) = params.get("itemId").and_then(Value::as_str) else {
                    return Vec::new();
                };
                let delta = params.get("delta").and_then(Value::as_str).unwrap_or("");
                if delta.is_empty() {
                    return Vec::new();
                }
                let mut events = Vec::new();
                if self.started_thinking.insert(item_id.to_owned()) {
                    events.push(AgentEvent::ThinkingStart {
                        key: thinking_key(item_id),
                    });
                }
                events.push(AgentEvent::ThinkingDelta {
                    key: thinking_key(item_id),
                    text: delta.to_owned(),
                });
                events
            }
            "turn/started" => {
                let Some(turn) = params.get("turn") else {
                    return Vec::new();
                };
                match turn.get("id").and_then(Value::as_str) {
                    Some(turn_id) => {
                        let turn_id = turn_id.to_owned();
                        self.turn_id = Some(turn_id.clone());
                        vec![AgentEvent::TurnStarted { turn_id }]
                    }
                    None => Vec::new(),
                }
            }
            "turn/completed" => {
                let Some(turn) = params.get("turn") else {
                    return Vec::new();
                };
                self.turn_id = None;
                self.started_text.clear();
                self.started_thinking.clear();
                self.async_questions.clear();
                vec![AgentEvent::TurnFinished(turn_finished(turn))]
            }
            _ => Vec::new(),
        }
    }

    fn item_started(&mut self, item: &Value) -> Vec<AgentEvent> {
        let Some(kind) = item.get("type").and_then(Value::as_str) else {
            return Vec::new();
        };
        let id = item.get("id").and_then(Value::as_str).unwrap_or("");
        match kind {
            "agentMessage" => {
                if !codex_async_question_prompts(item).is_empty() {
                    self.async_questions.insert(id.to_owned());
                    return Vec::new();
                }
                if self.started_text.insert(id.to_owned()) {
                    vec![AgentEvent::TextStart { key: text_key(id) }]
                } else {
                    Vec::new()
                }
            }
            "reasoning" => {
                if self.started_thinking.insert(id.to_owned()) {
                    vec![AgentEvent::ThinkingStart {
                        key: thinking_key(id),
                    }]
                } else {
                    Vec::new()
                }
            }
            "commandExecution" => {
                let command = item.get("command").and_then(Value::as_str).unwrap_or("");
                let cwd = item.get("cwd").and_then(Value::as_str).unwrap_or("");
                vec![AgentEvent::ToolCall {
                    tool_use_id: id.to_owned(),
                    name: "shell".to_owned(),
                    input: serde_json::json!({ "command": command, "cwd": cwd }),
                }]
            }
            "fileChange" => {
                let changes = item
                    .get("changes")
                    .cloned()
                    .unwrap_or_else(|| serde_json::json!([]));
                vec![AgentEvent::ToolCall {
                    tool_use_id: id.to_owned(),
                    name: "apply_patch".to_owned(),
                    input: serde_json::json!({ "changes": changes }),
                }]
            }
            "mcpToolCall" => {
                let server = item.get("server").and_then(Value::as_str).unwrap_or("");
                let tool = item.get("tool").and_then(Value::as_str).unwrap_or("tool");
                let name = if server.is_empty() {
                    tool.to_owned()
                } else {
                    format!("{server}.{tool}")
                };
                vec![AgentEvent::ToolCall {
                    tool_use_id: id.to_owned(),
                    name,
                    input: item.get("arguments").cloned().unwrap_or(Value::Null),
                }]
            }
            "dynamicToolCall" => {
                let name = item
                    .get("tool")
                    .and_then(Value::as_str)
                    .unwrap_or("tool")
                    .to_owned();
                vec![AgentEvent::ToolCall {
                    tool_use_id: id.to_owned(),
                    name,
                    input: item.get("arguments").cloned().unwrap_or(Value::Null),
                }]
            }
            _ => Vec::new(),
        }
    }

    fn item_completed(&mut self, item: &Value) -> Vec<AgentEvent> {
        let Some(kind) = item.get("type").and_then(Value::as_str) else {
            return Vec::new();
        };
        let id = item.get("id").and_then(Value::as_str).unwrap_or("");
        match kind {
            "agentMessage" => {
                let questions = codex_async_question_prompts(item);
                if !questions.is_empty() {
                    self.async_questions.remove(id);
                    self.started_text.remove(id);
                    let description = questions.first().map(|question| question.question.clone());
                    return vec![AgentEvent::QuestionRequest {
                        request_id: format!("async:{id}"),
                        raw_id: None,
                        tool_name: "request_user_input".to_owned(),
                        input: item.clone(),
                        description,
                        tool_use_id: (!id.is_empty()).then(|| id.to_owned()),
                        questions,
                        via_permission: false,
                        answer_as_message: true,
                    }];
                }
                let text = item
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let started = self.started_text.remove(id);
                vec![AgentEvent::TextComplete {
                    key: started.then(|| text_key(id)),
                    text,
                }]
            }
            "reasoning" => {
                let text = reasoning_text(item);
                let started = self.started_thinking.remove(id);
                vec![AgentEvent::ThinkingComplete {
                    key: started.then(|| thinking_key(id)),
                    text,
                }]
            }
            "commandExecution" => {
                let status = item.get("status").and_then(Value::as_str).unwrap_or("");
                let mut output = item
                    .get("aggregatedOutput")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                if output.is_empty() && status == "declined" {
                    output = "Denied".to_owned();
                }
                vec![AgentEvent::ToolResult {
                    tool_use_id: id.to_owned(),
                    content: output,
                    images: Vec::new(),
                    is_error: matches!(status, "failed" | "declined"),
                }]
            }
            "fileChange" => {
                let status = item.get("status").and_then(Value::as_str).unwrap_or("");
                let content = file_change_summary(item.get("changes"));
                vec![AgentEvent::ToolResult {
                    tool_use_id: id.to_owned(),
                    content,
                    images: Vec::new(),
                    is_error: matches!(status, "failed" | "declined"),
                }]
            }
            "mcpToolCall" => {
                let status = item.get("status").and_then(Value::as_str).unwrap_or("");
                let content = mcp_result_text(item);
                let images = mcp_result_images(item);
                vec![AgentEvent::ToolResult {
                    tool_use_id: id.to_owned(),
                    content,
                    images,
                    is_error: status == "failed",
                }]
            }
            "dynamicToolCall" => {
                let success = item.get("success").and_then(Value::as_bool).unwrap_or(true);
                let mut parts = Vec::new();
                if let Some(items) = item.get("contentItems").and_then(Value::as_array) {
                    for entry in items {
                        if let Some(text) = entry.get("text").and_then(Value::as_str) {
                            parts.push(text.to_owned());
                        }
                    }
                }
                let images = item
                    .get("contentItems")
                    .and_then(Value::as_array)
                    .map(|items| tool_images_of(items))
                    .unwrap_or_default();
                vec![AgentEvent::ToolResult {
                    tool_use_id: id.to_owned(),
                    content: parts.join("\n"),
                    images,
                    is_error: !success,
                }]
            }
            _ => Vec::new(),
        }
    }
}

impl SessionAdapter for CodexAdapter {
    fn parse_line(&mut self, line: &str) -> Vec<AgentEvent> {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            return Vec::new();
        };
        self.parse_value(&value)
    }
}

fn text_key(item_id: &str) -> String {
    format!("am:{item_id}")
}

fn thinking_key(item_id: &str) -> String {
    format!("rs:{item_id}")
}

fn jsonrpc_id_string(id: &Value) -> String {
    match id {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn reasoning_text(item: &Value) -> String {
    let mut parts: Vec<String> = Vec::new();
    for key in ["summary", "content"] {
        if let Some(entries) = item.get(key).and_then(Value::as_array) {
            for entry in entries {
                if let Some(text) = entry.get("text").and_then(Value::as_str) {
                    if !text.is_empty() {
                        parts.push(text.to_owned());
                    }
                } else if let Some(text) = entry.as_str()
                    && !text.is_empty()
                {
                    parts.push(text.to_owned());
                }
            }
        }
        if !parts.is_empty() {
            break;
        }
    }
    parts.join("\n\n")
}

fn file_change_summary(changes: Option<&Value>) -> String {
    let Some(changes) = changes.and_then(Value::as_array) else {
        return String::new();
    };
    let mut parts = Vec::new();
    for change in changes {
        let path = change.get("path").and_then(Value::as_str).unwrap_or("?");
        let kind = change
            .get("kind")
            .map(|kind| match kind {
                Value::String(text) => text.clone(),
                other => other.to_string(),
            })
            .unwrap_or_default();
        parts.push(format!("{path} ({kind})"));
        if let Some(diff) = change.get("diff").and_then(Value::as_str)
            && !diff.is_empty()
        {
            parts.push(diff.to_owned());
        }
    }
    parts.join("\n")
}

fn mcp_result_images(item: &Value) -> Vec<ToolImage> {
    item.get("result")
        .and_then(|result| result.get("content"))
        .and_then(Value::as_array)
        .map(|content| tool_images_of(content))
        .unwrap_or_default()
}

fn mcp_result_text(item: &Value) -> String {
    if let Some(error) = item.get("error").and_then(Value::as_str) {
        return error.to_owned();
    }
    let Some(result) = item.get("result") else {
        return String::new();
    };
    let mut parts = Vec::new();
    if let Some(content) = result.get("content").and_then(Value::as_array) {
        for entry in content {
            if let Some(text) = entry.get("text").and_then(Value::as_str) {
                parts.push(text.to_owned());
            }
        }
    }
    if parts.is_empty() {
        result.to_string()
    } else {
        parts.join("\n")
    }
}

fn thread_started(result: &Value) -> Option<AgentEvent> {
    let thread = result.get("thread")?;
    let session_id = thread.get("id").and_then(Value::as_str)?.to_owned();
    let model = result
        .get("model")
        .and_then(Value::as_str)
        .filter(|model| !model.is_empty())
        .map(str::to_owned);
    Some(AgentEvent::SessionStarted {
        session_id: Some(session_id),
        model,
        cwd: None,
    })
}

fn turn_id_of(result: &Value) -> Option<String> {
    result
        .get("turn")?
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn models_from_result(result: &Value) -> Option<AgentEvent> {
    let data = result.get("data")?.as_array()?;
    let models: Vec<ModelInfo> = data
        .iter()
        .filter(|model| {
            !model
                .get("hidden")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
        .filter_map(|model| {
            let id = model
                .get("model")
                .and_then(Value::as_str)
                .or_else(|| model.get("id").and_then(Value::as_str))?;
            let name = model
                .get("displayName")
                .and_then(Value::as_str)
                .filter(|name| !name.is_empty())
                .unwrap_or(id);
            Some(ModelInfo {
                id: id.to_owned(),
                provider: None,
                name: name.to_owned(),
                resolved: None,
                context_window: model
                    .get("contextWindow")
                    .or_else(|| model.get("context_window"))
                    .and_then(Value::as_u64)
                    .filter(|window| *window > 0),
                credit_multiplier: None,
                reasoning_efforts: model
                    .get("supportedReasoningEfforts")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| {
                                let id = item
                                    .get("reasoningEffort")
                                    .and_then(Value::as_str)
                                    .filter(|value| !value.is_empty())?;
                                let label = item
                                    .get("description")
                                    .and_then(Value::as_str)
                                    .filter(|value| !value.is_empty())
                                    .unwrap_or(id);
                                Some(crate::agent::events::EffortOption {
                                    id: id.to_owned(),
                                    label: label.to_owned(),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                default_effort: model
                    .get("defaultReasoningEffort")
                    .and_then(Value::as_str)
                    .filter(|value| !value.is_empty())
                    .map(str::to_owned),
                is_default: model
                    .get("isDefault")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            })
        })
        .collect();
    Some(AgentEvent::ModelsListed { models })
}

fn turn_finished(turn: &Value) -> TurnFinished {
    let status = turn.get("status").and_then(Value::as_str).unwrap_or("");
    let error_message = turn
        .get("error")
        .and_then(|error| error.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let duration_ms = turn.get("durationMs").and_then(Value::as_u64);
    let (subtype, is_error, result_text) = match status {
        "interrupted" => ("error_during_execution".to_owned(), true, String::new()),
        "failed" => (
            "error".to_owned(),
            true,
            if error_message.is_empty() {
                "Turn failed".to_owned()
            } else {
                error_message
            },
        ),
        _ => ("success".to_owned(), false, String::new()),
    };
    TurnFinished {
        subtype,
        is_error,
        result_text,
        session_id: None,
        total_cost_usd: None,
        num_turns: Some(1),
        duration_ms,
        usage: Usage::default(),
        context_window: None,
        context_tokens: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn feed(adapter: &mut CodexAdapter, frames: &[Value]) -> Vec<AgentEvent> {
        let mut events = Vec::new();
        for frame in frames {
            events.extend(adapter.parse_value(frame));
        }
        events
    }

    #[test]
    fn thread_start_and_models_responses_are_decoded() {
        let mut adapter = CodexAdapter::new();
        let events = feed(
            &mut adapter,
            &[
                json!({"jsonrpc":"2.0","id":"thread-start-1","result":{"thread":{"id":"th-1"},"model":"gpt-x"}}),
                json!({"jsonrpc":"2.0","id":"model-list-1","result":{"data":[
                    {"id":"gpt-x","model":"gpt-x","displayName":"GPT X","hidden":false,"isDefault":true},
                    {"id":"gpt-hidden","model":"gpt-hidden","displayName":"Hidden","hidden":true}
                ]}}),
            ],
        );
        assert!(matches!(
            &events[0],
            AgentEvent::SessionStarted { session_id: Some(id), model: Some(model), .. } if id == "th-1" && model == "gpt-x"
        ));
        match &events[1] {
            AgentEvent::ModelsListed { models } => {
                assert_eq!(models.len(), 1);
                assert_eq!(models[0].id, "gpt-x");
                assert_eq!(models[0].name, "GPT X");
                assert!(models[0].is_default);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn streamed_agent_message_is_reconciled_by_item_completed() {
        let mut adapter = CodexAdapter::new();
        let events = feed(
            &mut adapter,
            &[
                json!({"jsonrpc":"2.0","method":"item/started","params":{"item":{"type":"agentMessage","id":"m1","text":""}}}),
                json!({"jsonrpc":"2.0","method":"item/agentMessage/delta","params":{"itemId":"m1","delta":"Hel"}}),
                json!({"jsonrpc":"2.0","method":"item/agentMessage/delta","params":{"itemId":"m1","delta":"lo"}}),
                json!({"jsonrpc":"2.0","method":"item/completed","params":{"item":{"type":"agentMessage","id":"m1","text":"Hello!"}}}),
            ],
        );
        let starts: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                AgentEvent::TextStart { key } => Some(key.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(starts.len(), 1);
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::TextComplete { key: Some(key), text } if *key == starts[0] && text == "Hello!"
        )));
    }

    #[test]
    fn command_execution_and_approval_map_to_tool_card() {
        let mut adapter = CodexAdapter::new();
        let events = feed(
            &mut adapter,
            &[
                json!({"jsonrpc":"2.0","method":"item/started","params":{"item":{"type":"commandExecution","id":"call_1","command":"echo hi","cwd":"/tmp","status":"inProgress"}}}),
                json!({"jsonrpc":"2.0","id":0,"method":"item/commandExecution/requestApproval","params":{"threadId":"th-1","turnId":"tu-1","itemId":"call_1","command":"echo hi","cwd":"/tmp"}}),
                json!({"jsonrpc":"2.0","method":"item/completed","params":{"item":{"type":"commandExecution","id":"call_1","command":"echo hi","status":"completed","aggregatedOutput":"hi\n","exitCode":0}}}),
            ],
        );
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::ToolCall { tool_use_id, name, input }
                if tool_use_id == "call_1" && name == "shell" && input["command"] == "echo hi"
        )));
        let request = events
            .iter()
            .find_map(|event| match event {
                AgentEvent::PermissionRequest {
                    request_id,
                    raw_id,
                    tool_name,
                    tool_use_id,
                    description,
                    ..
                } => Some((
                    request_id.clone(),
                    raw_id.clone(),
                    tool_name.clone(),
                    tool_use_id.clone(),
                    description.clone(),
                )),
                _ => None,
            })
            .expect("approval request");
        assert_eq!(request.0, "0");
        assert_eq!(request.1, Some(json!(0)));
        assert_eq!(request.2, "shell");
        assert_eq!(request.3.as_deref(), Some("call_1"));
        assert_eq!(request.4.as_deref(), Some("echo hi"));
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::ToolResult { tool_use_id, content, images, is_error }
                if tool_use_id == "call_1" && content == "hi\n" && !is_error
        )));
    }

    #[test]
    fn request_user_input_becomes_question_request() {
        let mut adapter = CodexAdapter::new();
        let events = feed(
            &mut adapter,
            &[
                json!({"jsonrpc":"2.0","id":42,"method":"item/tool/requestUserInput","params":{"threadId":"th-1","turnId":"tu-1","itemId":"call_q","isBlocking":true,"questions":[{"id":"framework","header":"Framework","question":"Which framework?","isOther":false,"isSecret":false,"options":[{"label":"React","description":"UI library"},{"label":"Vue"}]}]}}),
                json!({"jsonrpc":"2.0","id":43,"method":"tool/requestUserInput","params":{"threadId":"th-1","turnId":"tu-1","itemId":"call_legacy","isBlocking":true,"questions":[{"id":"notes","header":"Notes","question":"Anything else?","isOther":true,"isSecret":false,"options":null}]}}),
            ],
        );
        let first = events
            .iter()
            .find_map(|event| match event {
                AgentEvent::QuestionRequest {
                    request_id,
                    raw_id,
                    tool_name,
                    tool_use_id,
                    description,
                    questions,
                    ..
                } if request_id == "42" => Some((
                    raw_id.clone(),
                    tool_name.clone(),
                    tool_use_id.clone(),
                    description.clone(),
                    questions.clone(),
                )),
                _ => None,
            })
            .expect("question request");
        assert_eq!(first.0, Some(json!(42)));
        assert_eq!(first.1, "request_user_input");
        assert_eq!(first.2.as_deref(), Some("call_q"));
        assert_eq!(first.3.as_deref(), Some("Which framework?"));
        assert_eq!(first.4.len(), 1);
        assert_eq!(first.4[0].key, "framework");
        assert_eq!(first.4[0].question, "Which framework?");
        assert_eq!(first.4[0].header.as_deref(), Some("Framework"));
        assert!(!first.4[0].multi_select);
        assert_eq!(
            first.4[0]
                .options
                .iter()
                .map(|option| (option.option_id.as_str(), option.name.as_str()))
                .collect::<Vec<_>>(),
            [("React", "React"), ("Vue", "Vue")]
        );
        assert_eq!(
            first.4[0].options[0].description.as_deref(),
            Some("UI library")
        );
        let legacy = events
            .iter()
            .find_map(|event| match event {
                AgentEvent::QuestionRequest {
                    request_id,
                    questions,
                    ..
                } if request_id == "43" => Some(questions),
                _ => None,
            })
            .expect("legacy question request");
        assert_eq!(legacy.len(), 1);
        assert_eq!(legacy[0].key, "notes");
        assert!(legacy[0].options.is_empty());
    }

    #[test]
    fn async_agent_message_questions_become_message_answers() {
        let mut adapter = CodexAdapter::new();
        let item = json!({
            "type": "agentMessage",
            "id": "call_async_q",
            "text": "Which framework?\n- React\n- Vue",
            "phase": "final_answer",
            "delivery": "async",
            "questions": [{
                "title": "Which framework?",
                "options": ["React", "Vue"]
            }]
        });
        let events = feed(
            &mut adapter,
            &[
                json!({"jsonrpc":"2.0","method":"item/started","params":{"item":item.clone(),"threadId":"th-1","turnId":"tu-1"}}),
                json!({"jsonrpc":"2.0","method":"item/completed","params":{"item":item.clone(),"threadId":"th-1","turnId":"tu-1"}}),
            ],
        );
        assert!(
            !events.iter().any(|event| matches!(
                event,
                AgentEvent::TextStart { .. } | AgentEvent::TextComplete { .. }
            )),
            "async question item should not also render as plain text: {events:#?}"
        );
        let Some(AgentEvent::QuestionRequest {
            request_id,
            raw_id,
            tool_name,
            tool_use_id,
            questions,
            answer_as_message,
            ..
        }) = events
            .iter()
            .find(|event| matches!(event, AgentEvent::QuestionRequest { .. }))
        else {
            panic!("expected async question request: {events:#?}");
        };
        assert_eq!(request_id, "async:call_async_q");
        assert!(raw_id.is_none());
        assert_eq!(tool_name, "request_user_input");
        assert_eq!(tool_use_id.as_deref(), Some("call_async_q"));
        assert!(*answer_as_message);
        assert_eq!(questions.len(), 1);
        assert_eq!(questions[0].key, "Which framework?");
        assert_eq!(questions[0].question, "Which framework?");
        assert_eq!(
            questions[0]
                .options
                .iter()
                .map(|option| option.option_id.as_str())
                .collect::<Vec<_>>(),
            ["React", "Vue"]
        );
    }

    #[test]
    fn turn_completed_statuses_map_to_turn_finished() {
        let mut adapter = CodexAdapter::new();
        let events = feed(
            &mut adapter,
            &[
                json!({"jsonrpc":"2.0","method":"turn/started","params":{"turn":{"id":"tu-1"}}}),
                json!({"jsonrpc":"2.0","method":"turn/completed","params":{"turn":{"id":"tu-1","status":"interrupted"}}}),
            ],
        );
        assert!(matches!(&events[0], AgentEvent::TurnStarted { turn_id } if turn_id == "tu-1"));
        assert!(matches!(
            events.last(),
            Some(AgentEvent::TurnFinished(info)) if info.is_error && info.subtype == "error_during_execution"
        ));

        let failed = feed(
            &mut adapter,
            &[
                json!({"jsonrpc":"2.0","method":"turn/started","params":{"turn":{"id":"tu-2"}}}),
                json!({"jsonrpc":"2.0","method":"turn/completed","params":{"turn":{"id":"tu-2","status":"failed","error":{"message":"boom"}}}}),
            ],
        );
        assert!(matches!(
            failed.last(),
            Some(AgentEvent::TurnFinished(info)) if info.is_error && info.result_text == "boom"
        ));
    }
}
