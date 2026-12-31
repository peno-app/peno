//! ACP JSON-RPC wire lines (newline-delimited JSON over stdio).

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};

use super::super::events::{AttachmentKind, InputAttachment, PermissionOption};
use super::super::provider::{base64_encode, prompt_with_attachment_paths};

pub const INIT_ID: &str = "acp-init";
pub const AUTH_ID: &str = "acp-authenticate";
pub const SESSION_NEW_ID: &str = "acp-session-new";
pub const SESSION_LOAD_ID: &str = "acp-session-load";
pub const SESSION_RESUME_ID: &str = "acp-session-resume";
pub const PROMPT_ID_PREFIX: &str = "acp-prompt";
pub const STEER_ID_PREFIX: &str = "acp-steer";
pub const SET_MODEL_ID_PREFIX: &str = "acp-set-model";
pub const SET_PERMISSION_MODE_ID_PREFIX: &str = "acp-set-permission-mode";
pub const SET_CONFIG_ID_PREFIX: &str = "acp-set-config";
pub const SESSION_DELETE_ID_PREFIX: &str = "acp-session-delete";
pub const RESOLVE_INTERRUPTION_ID_PREFIX: &str = "acp-resolve-interruption";

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn next_id(prefix: &str) -> String {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{n}")
}

fn encode(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

pub fn initialize_line() -> String {
    initialize_line_with_capabilities(json!({
        "fs": { "readTextFile": false, "writeTextFile": false }
    }))
}

/// `initialize` with provider-specific client capabilities layered into the
/// base `fs` capability (for example fx's `_meta.fx.configOptionUpdates`).
pub fn initialize_line_with_capabilities(client_capabilities: Value) -> String {
    encode(&json!({
        "jsonrpc": "2.0",
        "id": INIT_ID,
        "method": "initialize",
        "params": {
            "protocolVersion": 1,
            "clientCapabilities": client_capabilities
        }
    }))
}

/// `initialize` advertising ACP form elicitation (Qoder, Antigravity, OpenCode).
pub fn initialize_line_with_elicitation() -> String {
    initialize_line_with_capabilities(json!({
        "fs": { "readTextFile": false, "writeTextFile": false },
        "elicitation": { "form": {} }
    }))
}

pub fn authenticate_line(method_id: &str) -> String {
    encode(&json!({
        "jsonrpc": "2.0",
        "id": AUTH_ID,
        "method": "authenticate",
        "params": { "methodId": method_id }
    }))
}

pub fn session_new_line(cwd: &Path) -> String {
    encode(&json!({
        "jsonrpc": "2.0",
        "id": SESSION_NEW_ID,
        "method": "session/new",
        "params": { "cwd": cwd.to_string_lossy(), "mcpServers": [] }
    }))
}

/// Delete a session created only to probe capacities (`session/delete`).
pub fn session_delete_line(session_id: &str) -> String {
    encode(&json!({
        "jsonrpc": "2.0",
        "id": next_id(SESSION_DELETE_ID_PREFIX),
        "method": "session/delete",
        "params": { "sessionId": session_id }
    }))
}

pub fn session_load_line(cwd: &Path, session_id: &str) -> String {
    encode(&json!({
        "jsonrpc": "2.0",
        "id": SESSION_LOAD_ID,
        "method": "session/load",
        "params": {
            "sessionId": session_id,
            "cwd": cwd.to_string_lossy(),
            "mcpServers": []
        }
    }))
}

/// ACP `session/resume` (no transcript replay): used by agents that advertise
/// the resume capability instead of `session/load`.
pub fn session_resume_line(cwd: &Path, session_id: &str) -> String {
    encode(&json!({
        "jsonrpc": "2.0",
        "id": SESSION_RESUME_ID,
        "method": "session/resume",
        "params": {
            "sessionId": session_id,
            "cwd": cwd.to_string_lossy(),
            "mcpServers": []
        }
    }))
}

pub fn prompt_line(session_id: &str, text: &str) -> String {
    prompt_line_with_images(session_id, text, &[])
}

/// ACP `session/prompt` with optional inline images: `images` entries are
/// `(mime_type, base64_data)`.
pub fn prompt_line_with_images(
    session_id: &str,
    text: &str,
    images: &[(String, String)],
) -> String {
    encode(&json!({
        "jsonrpc": "2.0",
        "id": next_id(PROMPT_ID_PREFIX),
        "method": "session/prompt",
        "params": {
            "sessionId": session_id,
            "prompt": content_blocks(text, images)
        }
    }))
}

fn content_blocks(text: &str, images: &[(String, String)]) -> Vec<Value> {
    let mut blocks = vec![json!({ "type": "text", "text": text })];
    for (mime, data) in images {
        blocks.push(json!({
            "type": "image",
            "mimeType": mime,
            "data": data,
        }));
    }
    blocks
}

/// Split attachments into inline images and a prompt text listing the rest as
/// file paths.
fn split_attachments(
    text: &str,
    attachments: &[InputAttachment],
) -> (String, Vec<(String, String)>) {
    let images: Vec<(String, String)> = attachments
        .iter()
        .filter(|attachment| attachment.kind == AttachmentKind::Image)
        .filter_map(|attachment| {
            attachment
                .data
                .as_ref()
                .map(|data| (attachment.mime.clone(), base64_encode(data)))
        })
        .collect();
    let path_only: Vec<InputAttachment> = attachments
        .iter()
        .filter(|attachment| attachment.kind != AttachmentKind::Image || attachment.data.is_none())
        .cloned()
        .collect();
    (prompt_with_attachment_paths(text, &path_only), images)
}

/// Build an ACP `session/prompt` line with attached files and images: inline
/// images become ACP image blocks, while other attachments are appended as
/// file paths.
pub fn prompt_line_with_attachments(
    session_id: &str,
    text: &str,
    attachments: &[InputAttachment],
) -> String {
    let (prompt, images) = split_attachments(text, attachments);
    prompt_line_with_images(session_id, &prompt, &images)
}

/// CodeBuddy `session/steer`: inject a message into the running turn. It takes
/// `contentBlocks` where `session/prompt` takes `prompt`.
pub fn codebuddy_steer_line(
    session_id: &str,
    text: &str,
    attachments: &[InputAttachment],
) -> String {
    let (prompt, images) = split_attachments(text, attachments);
    encode(&json!({
        "jsonrpc": "2.0",
        "id": next_id(STEER_ID_PREFIX),
        "method": "session/steer",
        "params": {
            "sessionId": session_id,
            "contentBlocks": content_blocks(&prompt, &images)
        }
    }))
}

pub fn set_model_line(session_id: &str, model_id: &str) -> String {
    encode(&json!({
        "jsonrpc": "2.0",
        "id": next_id(SET_MODEL_ID_PREFIX),
        "method": "session/set_model",
        "params": { "sessionId": session_id, "modelId": model_id }
    }))
}

/// ACP `session/set_config_option` (e.g. reasoning effort / thought level).
pub fn set_config_option_line(session_id: &str, config_id: &str, value: &str) -> String {
    encode(&json!({
        "jsonrpc": "2.0",
        "id": next_id(SET_CONFIG_ID_PREFIX),
        "method": "session/set_config_option",
        "params": {
            "sessionId": session_id,
            "configId": config_id,
            "value": value
        }
    }))
}

/// Switch the session permission mode through a `mode` select config option.
/// Returns the JSON-RPC request id and encoded line so the caller can match the
/// response.
pub fn set_permission_mode_config_line(
    session_id: &str,
    config_id: &str,
    value: &str,
) -> (String, String) {
    let id = next_id(SET_PERMISSION_MODE_ID_PREFIX);
    let line = encode(&json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "session/set_config_option",
        "params": {
            "sessionId": session_id,
            "configId": config_id,
            "value": value
        }
    }));
    (id, line)
}

/// Fallback permission-mode switch for ACP agents that expose `session/set_mode`
/// without a live mode config option.
pub fn set_permission_mode_mode_line(session_id: &str, mode_id: &str) -> (String, String) {
    let id = next_id(SET_PERMISSION_MODE_ID_PREFIX);
    let line = encode(&json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "session/set_mode",
        "params": { "sessionId": session_id, "modeId": mode_id }
    }));
    (id, line)
}

/// Whether an ACP permission-mode write error is a transient mid-turn refusal
/// that can be retried once the turn settles.
pub fn is_permission_mode_busy(message: &str) -> bool {
    let lower = message.to_lowercase();
    [
        "busy",
        "in progress",
        "mid-turn",
        "turn is running",
        "session is running",
        "active turn",
        "while a turn",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// `session/cancel` is an ACP notification (no response expected).
pub fn cancel_line(session_id: &str) -> String {
    encode(&json!({
        "jsonrpc": "2.0",
        "method": "session/cancel",
        "params": { "sessionId": session_id }
    }))
}

/// Reply to an agent's `session/request_permission` request.
pub fn permission_response_line(raw_id: &Value, option_id: Option<&str>) -> String {
    let outcome = match option_id {
        Some(option_id) => json!({
            "outcome": { "outcome": "selected", "optionId": option_id }
        }),
        None => json!({ "outcome": { "outcome": "cancelled" } }),
    };
    encode(&json!({
        "jsonrpc": "2.0",
        "id": raw_id,
        "result": outcome
    }))
}

/// Reply to a Qoder `elicitation/create` form request. `answers` maps schema
/// property keys to a string (single choice) or string array (multi choice).
pub fn elicitation_response_line(raw_id: &Value, answers: Option<&[(String, Value)]>) -> String {
    let result = match answers {
        Some(answers) => {
            let content: serde_json::Map<String, Value> = answers
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            json!({ "action": "accept", "content": Value::Object(content) })
        }
        None => json!({ "action": "decline" }),
    };
    encode(&json!({
        "jsonrpc": "2.0",
        "id": raw_id,
        "result": result
    }))
}

/// Reply to a CodeBuddy `_codebuddy.ai/question` extension request. `answers`
/// maps question ids (`q_0`) or question texts to a string or string array.
pub fn codebuddy_question_response_line(
    raw_id: &Value,
    answers: Option<&[(String, Value)]>,
) -> String {
    let result = match answers {
        Some(answers) => {
            let map: serde_json::Map<String, Value> = answers
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            json!({
                "outcome": {
                    "outcome": "submitted",
                    "data": { "answers": Value::Object(map) }
                }
            })
        }
        None => json!({
            "outcome": {
                "outcome": "cancelled",
                "reason": "User cancelled"
            }
        }),
    };
    encode(&json!({
        "jsonrpc": "2.0",
        "id": raw_id,
        "result": result
    }))
}

/// Ask CodeBuddy to resolve a pending `AskUserQuestion` interruption with the
/// selected answers. `answers` maps question ids (`q_0`) or texts to a string
/// or string array.
pub fn codebuddy_resolve_interruption_line(
    session_id: &str,
    tool_call_id: &str,
    answers: Option<&[(String, Value)]>,
) -> String {
    let params = match answers {
        Some(answers) => {
            let map: serde_json::Map<String, Value> = answers
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            json!({
                "sessionId": session_id,
                "toolCallId": tool_call_id,
                "decision": "allow",
                "answers": Value::Object(map)
            })
        }
        None => json!({
            "sessionId": session_id,
            "toolCallId": tool_call_id,
            "decision": "deny"
        }),
    };
    encode(&json!({
        "jsonrpc": "2.0",
        "id": next_id(RESOLVE_INTERRUPTION_ID_PREFIX),
        "method": "_codebuddy.ai/resolveInterruption",
        "params": params
    }))
}

/// Older CodeBuddy builds used `allow`/`reject` as the option kind and put the
/// real semantics in the option id. Normalize known pairs for selection only;
/// the original option id is still echoed back to the agent.
fn normalized_kind(option: &PermissionOption) -> &str {
    match (option.kind.as_str(), option.option_id.as_str()) {
        ("allow", "allow_once") => "allow_once",
        ("allow", "allow_session") => "allow_always",
        ("reject", "deny") => "reject_once",
        _ => option.kind.as_str(),
    }
}

/// Pick an explicitly selected option id when it is offered; otherwise fall
/// back to the decision-based selection.
pub fn resolve_option(
    options: &[PermissionOption],
    selected: Option<&str>,
    allow: bool,
    always: bool,
) -> Option<String> {
    if let Some(selected) = selected
        && options.iter().any(|option| option.option_id == selected)
    {
        return Some(selected.to_owned());
    }
    select_option(options, allow, always)
}

/// Pick one of the agent's offered options for the user's decision.
pub fn select_option(options: &[PermissionOption], allow: bool, always: bool) -> Option<String> {
    let preferences: &[&str] = if !allow {
        &["reject_once", "reject_always"]
    } else if always {
        &["allow_always", "allow_once"]
    } else {
        &["allow_once"]
    };
    for wanted in preferences {
        if let Some(option) = options
            .iter()
            .find(|option| normalized_kind(option) == *wanted)
        {
            return Some(option.option_id.clone());
        }
    }
    if !allow
        && let Some(option) = options
            .iter()
            .find(|option| normalized_kind(option).starts_with("reject"))
    {
        return Some(option.option_id.clone());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn option(option_id: &str, kind: &str) -> PermissionOption {
        PermissionOption {
            option_id: option_id.to_owned(),
            name: option_id.to_owned(),
            kind: kind.to_owned(),
            description: None,
        }
    }

    #[test]
    fn prompt_line_carries_text_and_image_blocks() {
        let line =
            prompt_line_with_images("s1", "look", &[("image/png".to_owned(), "AAAA".to_owned())]);
        let value: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["method"], "session/prompt");
        assert_eq!(value["params"]["sessionId"], "s1");
        let prompt = value["params"]["prompt"].as_array().unwrap();
        assert_eq!(prompt.len(), 2);
        assert_eq!(prompt[0]["type"], "text");
        assert_eq!(prompt[0]["text"], "look");
        assert_eq!(prompt[1]["type"], "image");
        assert_eq!(prompt[1]["mimeType"], "image/png");
        assert_eq!(prompt[1]["data"], "AAAA");
    }

    #[test]
    fn permission_mode_lines_use_config_option_with_mode_fallback() {
        let (id, line) = set_permission_mode_config_line("s1", "mode", "fullAccess");
        let value: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["id"], id.as_str());
        assert_eq!(value["method"], "session/set_config_option");
        assert_eq!(value["params"]["sessionId"], "s1");
        assert_eq!(value["params"]["configId"], "mode");
        assert_eq!(value["params"]["value"], "fullAccess");

        let (id, line) = set_permission_mode_mode_line("s1", "yolo");
        let value: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["id"], id.as_str());
        assert_eq!(value["method"], "session/set_mode");
        assert_eq!(value["params"]["sessionId"], "s1");
        assert_eq!(value["params"]["modeId"], "yolo");
    }

    #[test]
    fn busy_mode_errors_are_classified_for_deferred_retry() {
        assert!(is_permission_mode_busy(
            "Session is busy while a turn is running"
        ));
        assert!(is_permission_mode_busy(
            "Cannot change mode while a turn is in progress"
        ));
        assert!(!is_permission_mode_busy(
            "Invalid params: Permission mode cannot be changed to yolo"
        ));
    }

    #[test]
    fn selects_fixed_and_legacy_permission_options() {
        let qoder = vec![
            option("proceed_always", "allow_always"),
            option("proceed_once", "allow_once"),
            option("cancel", "reject_once"),
        ];
        assert_eq!(
            select_option(&qoder, true, false).as_deref(),
            Some("proceed_once")
        );
        assert_eq!(
            select_option(&qoder, true, true).as_deref(),
            Some("proceed_always")
        );
        assert_eq!(
            select_option(&qoder, false, false).as_deref(),
            Some("cancel")
        );

        let legacy = vec![
            option("allow_session", "allow"),
            option("allow_once", "allow"),
            option("deny", "reject"),
        ];
        assert_eq!(
            select_option(&legacy, true, false).as_deref(),
            Some("allow_once")
        );
        assert_eq!(
            select_option(&legacy, true, true).as_deref(),
            Some("allow_session")
        );
        assert_eq!(
            select_option(&legacy, false, false).as_deref(),
            Some("deny")
        );
        assert_eq!(select_option(&[], true, false), None);
    }
}
