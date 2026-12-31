//! Types and codec for the Claude Code `stream-json` protocol (see `docs/claude-stream-json.md`).
//!
//! Inbound parsing is deliberately lenient: unknown fields are ignored and unknown
//! events map to [`Event::Unknown`], so CLI upgrades don't break us. Outbound objects
//! are built with `serde_json::json!` and match the observed wire format.

use serde_json::{Value, json};

use crate::agent::events::{ToolImage, Usage, tool_image_of, tool_images_of};

/// A tool-call permission request (`control_request` / `can_use_tool`).
#[derive(Debug, Clone, PartialEq)]
pub struct PermissionRequest {
    pub request_id: String,
    pub tool_name: String,
    pub input: Value,
    pub description: Option<String>,
    pub tool_use_id: Option<String>,
    /// Permission updates suggested by the CLI (for example `setMode`).
    pub permission_suggestions: Vec<Value>,
}

/// End of a turn (the `result` frame).
#[derive(Debug, Clone, PartialEq)]
pub struct TurnResult {
    pub subtype: String,
    pub is_error: bool,
    pub result_text: String,
    pub session_id: Option<String>,
    pub total_cost_usd: Option<f64>,
    pub num_turns: Option<u64>,
    pub duration_ms: Option<u64>,
    pub usage: Usage,
    pub context_window: Option<u64>,
}

/// An assistant content block.
#[derive(Debug, Clone, PartialEq)]
pub enum ContentBlock {
    Text {
        text: String,
    },
    Thinking {
        thinking: String,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
    },
    Other {
        kind: String,
    },
}

/// A streaming delta.
#[derive(Debug, Clone, PartialEq)]
pub enum Delta {
    Text(String),
    Thinking(String),
    InputJson(String),
    Other,
}

/// Subtypes of `event` inside `stream_event`.
#[derive(Debug, Clone, PartialEq)]
pub enum StreamEvent {
    MessageStart {
        id: Option<String>,
        model: Option<String>,
    },
    ContentBlockStart {
        index: usize,
        block: ContentBlock,
    },
    ContentBlockDelta {
        index: usize,
        delta: Delta,
    },
    ContentBlockStop {
        index: usize,
    },
    MessageDelta {
        stop_reason: Option<String>,
    },
    MessageStop,
    Other,
}

/// A parsed inbound event.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// `system/init`: session info and model.
    Init {
        session_id: Option<String>,
        model: Option<String>,
        cwd: Option<String>,
        permission_mode: Option<String>,
        slash_commands: Vec<String>,
        skills: Vec<String>,
    },
    /// `system/status` (e.g. `requesting`).
    Status {
        status: String,
    },
    /// `system/permission_denied`: a tool call the CLI denied on its own.
    PermissionDenied {
        tool_name: Option<String>,
        message: Option<String>,
    },
    /// Other `system` frames (hooks, thinking_tokens, ...).
    SystemOther {
        subtype: String,
    },
    Stream(StreamEvent),
    /// A complete assistant message.
    Assistant {
        message_id: Option<String>,
        blocks: Vec<ContentBlock>,
        parent_tool_use_id: Option<String>,
        session_id: Option<String>,
        usage: Option<Usage>,
    },
    /// A tool result carried inside a `user` frame.
    ToolResult {
        tool_use_id: String,
        content: String,
        images: Vec<ToolImage>,
        is_error: bool,
        tool_use_result: Option<Value>,
    },
    /// The `can_use_tool` variant of `control_request`.
    CanUseTool(PermissionRequest),
    /// The CLI's reply to a client `control_request` (e.g. interrupt).
    ControlResponse {
        request_id: Option<String>,
        success: bool,
        response: Value,
    },
    Result(TurnResult),
    Unknown,
}

/// Parse one stdout line. Non-JSON lines and unknown shapes map to [`Event::Unknown`].
pub fn parse_line(line: &str) -> Event {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return Event::Unknown;
    };
    parse_value(&value)
}

/// Parse an already deserialized JSON value.
pub fn parse_value(value: &Value) -> Event {
    let Some(kind) = value.get("type").and_then(Value::as_str) else {
        return Event::Unknown;
    };
    match kind {
        "system" => parse_system(value),
        "stream_event" => match value.get("event") {
            Some(event) => Event::Stream(parse_stream_event(event)),
            None => Event::Unknown,
        },
        "assistant" => {
            let Some(message) = value.get("message") else {
                return Event::Unknown;
            };
            let usage = parse_usage(message.get("usage"));
            Event::Assistant {
                message_id: str_of(message.get("id")),
                blocks: parse_blocks(message.get("content")),
                parent_tool_use_id: str_of(value.get("parent_tool_use_id")),
                session_id: str_of(value.get("session_id")),
                usage: usage.context_tokens().map(|_| usage),
            }
        }
        "user" => parse_user(value),
        "control_request" => parse_control_request(value),
        "control_response" => {
            let response = value.get("response").cloned().unwrap_or(Value::Null);
            Event::ControlResponse {
                request_id: str_of(response.get("request_id")),
                success: response.get("subtype").and_then(Value::as_str) == Some("success"),
                response,
            }
        }
        "result" => parse_result(value),
        _ => Event::Unknown,
    }
}

fn parse_system(value: &Value) -> Event {
    let subtype = value.get("subtype").and_then(Value::as_str).unwrap_or("");
    match subtype {
        "init" => Event::Init {
            session_id: str_of(value.get("session_id")),
            model: str_of(value.get("model")),
            cwd: str_of(value.get("cwd")),
            permission_mode: str_of(value.get("permissionMode")),
            slash_commands: string_list(value.get("slash_commands")),
            skills: string_list(value.get("skills")),
        },
        "status" => Event::Status {
            status: value
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
        },
        "permission_denied" => Event::PermissionDenied {
            tool_name: str_of(value.get("tool_name")),
            message: str_of(value.get("message")),
        },
        other => Event::SystemOther {
            subtype: other.to_owned(),
        },
    }
}

fn parse_user(value: &Value) -> Event {
    let Some(message) = value.get("message") else {
        return Event::Unknown;
    };
    let Some(blocks) = message.get("content").and_then(Value::as_array) else {
        return Event::Unknown;
    };
    let result = blocks
        .iter()
        .find(|block| block.get("type").and_then(Value::as_str) == Some("tool_result"));
    let Some(block) = result else {
        return Event::Unknown;
    };
    let is_error = block
        .get("is_error")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Event::ToolResult {
        tool_use_id: str_of(block.get("tool_use_id")).unwrap_or_default(),
        content: content_text(block.get("content")),
        images: content_images(block.get("content")),
        is_error,
        tool_use_result: value.get("tool_use_result").cloned(),
    }
}

fn parse_control_request(value: &Value) -> Event {
    let request_id = str_of(value.get("request_id")).unwrap_or_default();
    let Some(request) = value.get("request") else {
        return Event::Unknown;
    };
    match request.get("subtype").and_then(Value::as_str) {
        Some("can_use_tool") => Event::CanUseTool(PermissionRequest {
            request_id,
            tool_name: str_of(request.get("tool_name"))
                .or_else(|| str_of(request.get("display_name")))
                .unwrap_or_else(|| "tool".to_owned()),
            input: request.get("input").cloned().unwrap_or_else(|| json!({})),
            description: str_of(request.get("description")),
            tool_use_id: str_of(request.get("tool_use_id")),
            permission_suggestions: request
                .get("permission_suggestions")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        }),
        _ => Event::Unknown,
    }
}

fn parse_result(value: &Value) -> Event {
    Event::Result(TurnResult {
        subtype: value
            .get("subtype")
            .and_then(Value::as_str)
            .unwrap_or("success")
            .to_owned(),
        is_error: value
            .get("is_error")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        result_text: str_of(value.get("result")).unwrap_or_default(),
        session_id: str_of(value.get("session_id")),
        total_cost_usd: value.get("total_cost_usd").and_then(Value::as_f64),
        num_turns: value.get("num_turns").and_then(Value::as_u64),
        duration_ms: value.get("duration_ms").and_then(Value::as_u64),
        usage: parse_usage(value.get("usage")),
        context_window: parse_context_window(value),
    })
}

fn parse_stream_event(event: &Value) -> StreamEvent {
    match event.get("type").and_then(Value::as_str) {
        Some("message_start") => {
            let message = event.get("message");
            StreamEvent::MessageStart {
                id: message.and_then(|m| str_of(m.get("id"))),
                model: message.and_then(|m| str_of(m.get("model"))),
            }
        }
        Some("content_block_start") => StreamEvent::ContentBlockStart {
            index: index_of(event),
            block: event
                .get("content_block")
                .map(parse_block)
                .unwrap_or(ContentBlock::Other {
                    kind: "unknown".to_owned(),
                }),
        },
        Some("content_block_delta") => {
            let delta = event.get("delta");
            let kind = delta.and_then(|d| d.get("type")).and_then(Value::as_str);
            let delta = match kind {
                Some("text_delta") => Delta::Text(
                    delta
                        .and_then(|d| d.get("text"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                ),
                Some("thinking_delta") => Delta::Thinking(
                    delta
                        .and_then(|d| d.get("thinking"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                ),
                Some("input_json_delta") => Delta::InputJson(
                    delta
                        .and_then(|d| d.get("partial_json"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                ),
                _ => Delta::Other,
            };
            StreamEvent::ContentBlockDelta {
                index: index_of(event),
                delta,
            }
        }
        Some("content_block_stop") => StreamEvent::ContentBlockStop {
            index: index_of(event),
        },
        Some("message_delta") => StreamEvent::MessageDelta {
            stop_reason: event
                .get("delta")
                .and_then(|d| d.get("stop_reason"))
                .and_then(Value::as_str)
                .map(str::to_owned),
        },
        Some("message_stop") => StreamEvent::MessageStop,
        _ => StreamEvent::Other,
    }
}

fn index_of(event: &Value) -> usize {
    event.get("index").and_then(Value::as_u64).unwrap_or(0) as usize
}

fn parse_blocks(content: Option<&Value>) -> Vec<ContentBlock> {
    match content {
        Some(Value::Array(blocks)) => blocks.iter().map(parse_block).collect(),
        Some(Value::String(text)) => vec![ContentBlock::Text { text: text.clone() }],
        _ => Vec::new(),
    }
}

fn parse_block(block: &Value) -> ContentBlock {
    match block.get("type").and_then(Value::as_str) {
        Some("text") => ContentBlock::Text {
            text: str_of(block.get("text")).unwrap_or_default(),
        },
        Some("thinking") => ContentBlock::Thinking {
            thinking: str_of(block.get("thinking")).unwrap_or_default(),
        },
        Some("tool_use") => ContentBlock::ToolUse {
            id: str_of(block.get("id")).unwrap_or_default(),
            name: str_of(block.get("name")).unwrap_or_else(|| "tool".to_owned()),
            input: block.get("input").cloned().unwrap_or_else(|| json!({})),
        },
        Some(other) => ContentBlock::Other {
            kind: other.to_owned(),
        },
        None => ContentBlock::Other {
            kind: "unknown".to_owned(),
        },
    }
}

/// Context window reported on a result frame. Claude Code puts it on each
/// entry of `modelUsage` (`{ "<model>": { "contextWindow": 200000, ... } }`);
/// also accept a top-level field for forward/backward compatibility.
pub(super) fn parse_context_window(value: &Value) -> Option<u64> {
    let field = |obj: &Value| {
        obj.get("contextWindow")
            .or_else(|| obj.get("context_window"))
            .and_then(Value::as_u64)
            .filter(|window| *window > 0)
    };
    if let Some(window) = field(value) {
        return Some(window);
    }
    value
        .get("modelUsage")
        .and_then(Value::as_object)
        .and_then(|usage| usage.values().filter_map(field).max())
}

pub(super) fn parse_usage(usage: Option<&Value>) -> Usage {
    let n = |key: &str| {
        usage
            .and_then(|u| u.get(key))
            .and_then(Value::as_u64)
            .unwrap_or(0)
    };
    Usage {
        input_tokens: n("input_tokens"),
        output_tokens: n("output_tokens"),
        cache_read_input_tokens: n("cache_read_input_tokens"),
        cache_creation_input_tokens: n("cache_creation_input_tokens"),
    }
}

fn str_of(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_owned)
}

fn string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Inline images carried in a tool result content array.
fn content_images(content: Option<&Value>) -> Vec<ToolImage> {
    match content {
        Some(Value::Array(blocks)) => tool_images_of(blocks),
        Some(value @ Value::Object(_)) => tool_image_of(value).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// Tool results/outputs may be a string or an array of content blocks; flatten to plain text.
fn content_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter_map(|block| match block {
                Value::String(text) => Some(text.clone()),
                Value::Object(_) => block
                    .get("text")
                    .and_then(Value::as_str)
                    .or_else(|| block.get("content").and_then(Value::as_str))
                    .map(str::to_owned),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

// --- Outbound -----------------------------------------------------------

/// A user message (stdin).
pub fn user_message(text: &str) -> Value {
    user_message_with_images(text, &[])
}

/// A user message with optional base64 images:
/// `images` entries are `(mime_type, base64_data)`.
pub fn user_message_with_images(text: &str, images: &[(String, String)]) -> Value {
    let mut content = vec![json!({ "type": "text", "text": text })];
    for (mime, data) in images {
        content.push(json!({
            "type": "image",
            "source": {
                "type": "base64",
                "media_type": mime,
                "data": data,
            }
        }));
    }
    json!({
        "type": "user",
        "message": {
            "role": "user",
            "content": content
        }
    })
}

/// A user message injected into a running turn with a CLI priority hint
/// (`"now"` ends the current step at once; `"next"` joins the next request).
pub fn user_message_with_priority(
    text: &str,
    images: &[(String, String)],
    priority: &str,
) -> Value {
    let mut message = user_message_with_images(text, images);
    if let Value::Object(map) = &mut message {
        map.insert("priority".to_owned(), Value::String(priority.to_owned()));
    }
    message
}

/// Allow a tool call once. `input` is the request's `input` echoed back verbatim.
pub fn allow_response(request_id: &str, input: &Value) -> Value {
    json!({
        "type": "control_response",
        "response": {
            "subtype": "success",
            "request_id": request_id,
            "response": { "behavior": "allow", "updatedInput": input }
        }
    })
}

/// Allow a tool call and apply the CLI's suggested permission updates (for
/// example switching the session to `acceptEdits`) for the rest of the session.
pub fn allow_response_with_permissions(
    request_id: &str,
    input: &Value,
    updated_permissions: &[Value],
) -> Value {
    json!({
        "type": "control_response",
        "response": {
            "subtype": "success",
            "request_id": request_id,
            "response": {
                "behavior": "allow",
                "updatedInput": input,
                "updatedPermissions": updated_permissions
            }
        }
    })
}

/// Deny a tool call.
pub fn deny_response(request_id: &str, message: &str) -> Value {
    json!({
        "type": "control_response",
        "response": {
            "subtype": "success",
            "request_id": request_id,
            "response": { "behavior": "deny", "message": message }
        }
    })
}

/// Interrupt the current turn (`control_request` / `interrupt`).
pub fn interrupt_request(request_id: &str) -> Value {
    json!({
        "type": "control_request",
        "request_id": request_id,
        "request": { "subtype": "interrupt" }
    })
}

/// Ask the CLI for its model catalog (`control_request` / `list_models`).
pub fn list_models_request(request_id: &str) -> Value {
    json!({
        "type": "control_request",
        "request_id": request_id,
        "request": { "subtype": "list_models" }
    })
}

/// Request id prefix that marks the reply to a `set_model` request.
pub const SET_MODEL_ID_PREFIX: &str = "set-model-";

/// Request id prefix that marks the reply to a `set_permission_mode` request.
pub const SET_PERMISSION_MODE_ID_PREFIX: &str = "set-permission-mode-";

/// Switch the session's model (`control_request` / `set_model`).
pub fn set_model_request(request_id: &str, model: &str) -> Value {
    json!({
        "type": "control_request",
        "request_id": request_id,
        "request": { "subtype": "set_model", "model": model }
    })
}

/// Switch the session's permission mode (`control_request` / `set_permission_mode`).
pub fn set_permission_mode_request(request_id: &str, mode: &str) -> Value {
    json!({
        "type": "control_request",
        "request_id": request_id,
        "request": { "subtype": "set_permission_mode", "mode": mode }
    })
}

/// Generate a request id (no uuid crate needed: timestamp + counter is unique locally).
pub fn new_request_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("req-{now:x}-{n:x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn fixture(name: &str) -> Vec<Event> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures")
            .join(name);
        let text = fs::read_to_string(&path).expect("fixture");
        text.lines()
            .filter(|line| !line.trim().is_empty())
            .map(parse_line)
            .collect()
    }

    #[test]
    fn parses_basic_stream_fixture() {
        let events = fixture("stream-basic.jsonl");
        assert!(matches!(
            &events[0],
            Event::Init { session_id: Some(id), model: Some(_), cwd: Some(_), .. } if !id.is_empty()
        ));
        assert!(events.iter().any(
            |e| matches!(e, Event::Stream(StreamEvent::ContentBlockDelta { delta: Delta::Text(t), .. }) if !t.is_empty())
        ));
        assert!(events.iter().any(|e| matches!(
            e,
            Event::Assistant { blocks, .. } if blocks.iter().any(|b| matches!(b, ContentBlock::ToolUse { name, .. } if name == "Read"))
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            Event::ToolResult { tool_use_id, content, .. } if !tool_use_id.is_empty() && !content.is_empty()
        )));
        let result = events
            .iter()
            .find_map(|e| match e {
                Event::Result(r) => Some(r),
                _ => None,
            })
            .expect("result frame");
        assert_eq!(result.subtype, "success");
        assert!(!result.is_error);
        assert!(result.total_cost_usd.unwrap_or(0.0) > 0.0);
        assert!(!result.result_text.is_empty());
        assert!(result.usage.output_tokens > 0);
    }

    #[test]
    fn parses_permission_fixture() {
        let events = fixture("stream-tool-permission.jsonl");
        let request = events
            .iter()
            .find_map(|e| match e {
                Event::CanUseTool(r) => Some(r),
                _ => None,
            })
            .expect("can_use_tool");
        assert_eq!(request.tool_name, "Write");
        assert!(!request.request_id.is_empty());
        assert!(request.input.get("file_path").is_some());
        assert!(request.tool_use_id.is_some());
        assert_eq!(
            request.permission_suggestions,
            vec![json!({"type": "setMode", "mode": "acceptEdits", "destination": "session"})]
        );
    }

    #[test]
    fn allow_response_with_permissions_echoes_session_updates() {
        let input = json!({"file_path": "/tmp/note.txt"});
        let suggestions =
            vec![json!({"type": "setMode", "mode": "acceptEdits", "destination": "session"})];
        let response = allow_response_with_permissions("req-1", &input, &suggestions);
        assert_eq!(response["response"]["response"]["behavior"], "allow");
        assert_eq!(response["response"]["response"]["updatedInput"], input);
        assert_eq!(
            response["response"]["response"]["updatedPermissions"],
            json!(suggestions)
        );
    }

    #[test]
    fn unknown_lines_and_fields_are_tolerated() {
        assert_eq!(parse_line("not json"), Event::Unknown);
        assert_eq!(parse_line(r#"{"type":"something_new"}"#), Event::Unknown);
        assert_eq!(
            parse_line(r#"{"type":"system","subtype":"whatever"}"#),
            Event::SystemOther {
                subtype: "whatever".into()
            }
        );
        // extra fields don't affect parsing
        let ev = parse_line(
            r#"{"type":"result","subtype":"success","future_field":{"a":1},"is_error":false,"result":"ok"}"#,
        );
        assert!(matches!(ev, Event::Result(r) if r.result_text == "ok"));
    }

    #[test]
    fn permission_denied_and_status_parse() {
        assert_eq!(
            parse_line(
                r#"{"type":"system","subtype":"permission_denied","tool_name":"Write","message":"nope"}"#
            ),
            Event::PermissionDenied {
                tool_name: Some("Write".into()),
                message: Some("nope".into())
            }
        );
        assert_eq!(
            parse_line(r#"{"type":"system","subtype":"status","status":"requesting"}"#),
            Event::Status {
                status: "requesting".into()
            }
        );
    }

    #[test]
    fn control_response_parses() {
        let ev = parse_line(
            r#"{"type":"control_response","response":{"subtype":"success","request_id":"abc","response":{"still_queued":[]}}}"#,
        );
        match ev {
            Event::ControlResponse {
                request_id,
                success,
                ..
            } => {
                assert_eq!(request_id.as_deref(), Some("abc"));
                assert!(success);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn outbound_messages_have_expected_shape() {
        let msg = user_message("hi");
        assert_eq!(msg["type"], "user");
        assert_eq!(msg["message"]["role"], "user");
        assert_eq!(msg["message"]["content"][0]["type"], "text");
        assert_eq!(msg["message"]["content"][0]["text"], "hi");

        let input = json!({"file_path": "/a.txt"});
        let allow = allow_response("req-1", &input);
        assert_eq!(allow["type"], "control_response");
        assert_eq!(allow["response"]["subtype"], "success");
        assert_eq!(allow["response"]["request_id"], "req-1");
        assert_eq!(allow["response"]["response"]["behavior"], "allow");
        assert_eq!(allow["response"]["response"]["updatedInput"], input);

        let deny = deny_response("req-2", "no");
        assert_eq!(deny["response"]["response"]["behavior"], "deny");
        assert_eq!(deny["response"]["response"]["message"], "no");

        let interrupt = interrupt_request("req-3");
        assert_eq!(interrupt["type"], "control_request");
        assert_eq!(interrupt["request"]["subtype"], "interrupt");

        let models = list_models_request("req-4");
        assert_eq!(models["type"], "control_request");
        assert_eq!(models["request"]["subtype"], "list_models");

        let set_model = set_model_request("req-5", "sonnet");
        assert_eq!(set_model["type"], "control_request");
        assert_eq!(set_model["request"]["subtype"], "set_model");
        assert_eq!(set_model["request"]["model"], "sonnet");

        assert!(serde_json::to_string(&allow).is_ok());
    }

    #[test]
    fn init_parses_slash_commands_and_user_message_carries_images() {
        let ev = parse_line(
            r#"{"type":"system","subtype":"init","session_id":"s1","model":"m","cwd":"/tmp","slash_commands":["review","deploy"],"skills":["deploy","ops"]}"#,
        );
        match ev {
            Event::Init {
                slash_commands,
                skills,
                ..
            } => {
                assert_eq!(slash_commands, vec!["review", "deploy"]);
                assert_eq!(skills, vec!["deploy", "ops"]);
            }
            other => panic!("unexpected {other:?}"),
        }
        let msg = user_message_with_images("look", &[("image/png".to_owned(), "AAAA".to_owned())]);
        let content = msg["message"]["content"].as_array().unwrap();
        assert_eq!(content.len(), 2);
        assert_eq!(content[1]["type"], "image");
        assert_eq!(content[1]["source"]["media_type"], "image/png");
        assert_eq!(content[1]["source"]["data"], "AAAA");
    }

    #[test]
    fn tool_result_extracts_inline_images() {
        let ev = parse_line(
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_1","content":[{"type":"text","text":"Read image"},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"iVBORw0KGgo="}}]}]}}"#,
        );
        match ev {
            Event::ToolResult {
                tool_use_id,
                content,
                images,
                is_error,
                ..
            } => {
                assert_eq!(tool_use_id, "toolu_1");
                assert_eq!(content, "Read image");
                assert!(!is_error);
                assert_eq!(images.len(), 1);
                assert_eq!(images[0].mime, "image/png");
                assert_eq!(images[0].data, "iVBORw0KGgo=");
                assert!(images[0].data_uri().starts_with("data:image/png;base64,"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn result_parses_context_window_from_model_usage() {
        let ev = parse_line(
            r#"{"type":"result","subtype":"success","is_error":false,"result":"ok","session_id":"s1","usage":{"input_tokens":12,"output_tokens":8},"modelUsage":{"claude-sonnet":{"inputTokens":12,"contextWindow":200000}}}"#,
        );
        match ev {
            Event::Result(result) => {
                assert_eq!(result.context_window, Some(200_000));
                assert_eq!(result.usage.context_tokens(), Some(20));
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
