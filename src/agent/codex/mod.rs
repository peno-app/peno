//! Codex provider: launches `codex app-server` and speaks its JSON-RPC
//! protocol over stdio JSONL (initialize, thread/start|resume, turn/start,
//! model/list, turn/interrupt, approval server requests).

pub mod adapter;
pub mod history;

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};

use super::events::ModelInfo;
use super::provider::{Provider, ProviderKind, SessionAdapter};
use super::reducer::{Item, Reducer};
use adapter::CodexAdapter;

/// The single Codex provider instance.
pub static INSTANCE: CodexProvider = CodexProvider;

/// CodexProvider: the `Provider` implementation for Codex.
pub struct CodexProvider;

/// Launch arguments: the JSON-RPC app server over stdio.
pub const BASE_ARGS: &[&str] = &["app-server"];

/// Executable: `codex` from PATH by default; tests override it with `NSH_CODEX_BIN`.
pub fn program() -> String {
    std::env::var("NSH_CODEX_BIN")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "codex".to_owned())
}

/// Launch arguments; resuming happens over the protocol (`thread/resume`).
pub fn launch_args() -> Vec<String> {
    BASE_ARGS.iter().map(|arg| (*arg).to_owned()).collect()
}

/// A request id with a method tag; the adapter reads the tag from the response.
fn request_id(prefix: &str) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{n}")
}

fn encode(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

fn params_with_model(
    mut params: Value,
    model: Option<&ModelInfo>,
    effort: Option<&str>,
) -> Value {
    if let Some(model) = model {
        params["model"] = json!(model.id);
    }
    if let Some(effort) = effort.filter(|effort| !effort.is_empty()) {
        params["effort"] = json!(effort);
    }
    params
}

impl Provider for CodexProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Codex
    }

    fn program(&self) -> String {
        program()
    }

    fn launch_args(&self, _resume: Option<&str>, _effort: Option<&str>) -> Vec<String> {
        launch_args()
    }

    fn adapter(&self, _resume: Option<&str>) -> Box<dyn SessionAdapter> {
        Box::new(CodexAdapter::new())
    }

    fn initial_lines(
        &self,
        cwd: &Path,
        resume: Option<&str>,
        model: Option<&ModelInfo>,
    ) -> Vec<String> {
        let initialize = json!({
            "jsonrpc": "2.0",
            "id": request_id("initialize"),
            "method": "initialize",
            "params": {
                "clientInfo": {
                    "name": "native-agent-ide",
                    "title": "Native Agent IDE",
                    "version": env!("CARGO_PKG_VERSION"),
                },
                "capabilities": {
                    "experimentalApi": false,
                    "requestAttestation": false,
                },
            },
        });
        let initialized = json!({ "jsonrpc": "2.0", "method": "initialized" });
        let open_thread = match resume {
            Some(thread_id) => json!({
                "jsonrpc": "2.0",
                "id": request_id("thread-resume"),
                "method": "thread/resume",
                "params": params_with_model(
                    json!({ "threadId": thread_id }),
                    model,
                    None,
                ),
            }),
            None => json!({
                "jsonrpc": "2.0",
                "id": request_id("thread-start"),
                "method": "thread/start",
                "params": params_with_model(
                    json!({
                        "cwd": cwd.to_string_lossy(),
                        "approvalPolicy": "on-request",
                        "sandbox": "workspace-write",
                    }),
                    model,
                    None,
                ),
            }),
        };
        vec![
            encode(&initialize),
            encode(&initialized),
            encode(&open_thread),
        ]
    }

    fn user_message_line(
        &self,
        text: &str,
        session_id: Option<&str>,
        model: Option<&ModelInfo>,
        effort: Option<&str>,
    ) -> Option<String> {
        let thread_id = session_id?;
        let params = params_with_model(
            json!({
                "threadId": thread_id,
                "input": [{ "type": "text", "text": text }],
            }),
            model,
            effort,
        );
        Some(encode(&json!({
            "jsonrpc": "2.0",
            "id": request_id("turn-start"),
            "method": "turn/start",
            "params": params,
        })))
    }

    fn allow_line(
        &self,
        request_id: &str,
        raw_id: Option<&Value>,
        _input: &Value,
    ) -> Option<String> {
        let id = raw_id
            .cloned()
            .unwrap_or_else(|| Value::String(request_id.to_owned()));
        Some(encode(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "decision": "accept" },
        })))
    }

    fn deny_line(
        &self,
        request_id: &str,
        raw_id: Option<&Value>,
        _message: &str,
    ) -> Option<String> {
        let id = raw_id
            .cloned()
            .unwrap_or_else(|| Value::String(request_id.to_owned()));
        Some(encode(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "decision": "decline" },
        })))
    }

    fn interrupt_line(
        &self,
        session_id: Option<&str>,
        turn_id: Option<&str>,
    ) -> Option<String> {
        let (thread_id, turn_id) = (session_id?, turn_id?);
        Some(encode(&json!({
            "jsonrpc": "2.0",
            "id": request_id("interrupt"),
            "method": "turn/interrupt",
            "params": { "threadId": thread_id, "turnId": turn_id },
        })))
    }

    fn models_request_line(&self) -> String {
        encode(&json!({
            "jsonrpc": "2.0",
            "id": request_id("model-list"),
            "method": "model/list",
            "params": {},
        }))
    }

    fn set_model_line(&self, _session_id: Option<&str>, _model: &ModelInfo) -> Option<String> {
        // Codex carries the model override on the next `turn/start` request.
        None
    }

    fn list_sessions(&self, cwd: &Path) -> Vec<String> {
        history::list_sessions(cwd)
    }

    fn recent_sessions(&self, cwd: &Path, limit: usize) -> Vec<String> {
        history::list_sessions_limited(cwd, limit)
    }

    fn load_history(&self, cwd: &Path, session_id: &str) -> Option<(Reducer, Vec<Item>)> {
        history::load_session_history(cwd, session_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn parse(line: &str) -> Value {
        serde_json::from_str(line).unwrap()
    }

    #[test]
    fn initial_lines_handshake_and_thread_start_or_resume() {
        let lines = INSTANCE.initial_lines(Path::new("/example/project"), None, None);
        assert_eq!(lines.len(), 3);
        let initialize = parse(&lines[0]);
        assert_eq!(initialize["method"], "initialize");
        assert_eq!(initialize["params"]["clientInfo"]["name"], "native-agent-ide");
        let initialized = parse(&lines[1]);
        assert_eq!(initialized["method"], "initialized");
        let start = parse(&lines[2]);
        assert_eq!(start["method"], "thread/start");
        assert_eq!(start["params"]["cwd"], "/example/project");
        assert_eq!(start["params"]["approvalPolicy"], "on-request");

        let model = ModelInfo {
            id: "gpt-x".to_owned(),
            provider: None,
            name: "GPT X".to_owned(),
            resolved: None,
            context_window: None,
            reasoning_efforts: Vec::new(),
            default_effort: None,
        };
        let resumed = INSTANCE.initial_lines(
            Path::new("/example/project"),
            Some("th-1"),
            Some(&model),
        );
        let resume = parse(&resumed[2]);
        assert_eq!(resume["method"], "thread/resume");
        assert_eq!(resume["params"]["threadId"], "th-1");
        assert_eq!(resume["params"]["model"], "gpt-x");
    }

    #[test]
    fn turn_start_waits_for_thread_and_carries_model() {
        assert!(INSTANCE.user_message_line("hello", None, None, None).is_none());

        let model = ModelInfo {
            id: "gpt-y".to_owned(),
            provider: None,
            name: "GPT Y".to_owned(),
            resolved: None,
            context_window: None,
            reasoning_efforts: Vec::new(),
            default_effort: None,
        };
        let line = INSTANCE
            .user_message_line("hello", Some("th-1"), Some(&model), None)
            .unwrap();
        let request = parse(&line);
        assert_eq!(request["method"], "turn/start");
        assert_eq!(request["params"]["threadId"], "th-1");
        assert_eq!(request["params"]["model"], "gpt-y");
        assert_eq!(request["params"]["input"][0]["text"], "hello");
        let with_effort = INSTANCE
            .user_message_line("hello", Some("th-1"), Some(&model), Some("high"))
            .unwrap();
        let request = parse(&with_effort);
        assert_eq!(request["params"]["effort"], "high");
    }

    #[test]
    fn approvals_and_interrupt_are_jsonrpc_requests() {
        let raw_id = json!(0);
        let allow = parse(
            &INSTANCE
                .allow_line("0", Some(&raw_id), &json!({}))
                .unwrap(),
        );
        assert_eq!(allow["id"], 0);
        assert_eq!(allow["result"]["decision"], "accept");

        let deny = parse(
            &INSTANCE
                .deny_line("0", Some(&raw_id), "no")
                .unwrap(),
        );
        assert_eq!(deny["result"]["decision"], "decline");

        assert!(INSTANCE.interrupt_line(Some("th-1"), None).is_none());
        let interrupt = parse(
            &INSTANCE
                .interrupt_line(Some("th-1"), Some("tu-1"))
                .unwrap(),
        );
        assert_eq!(interrupt["method"], "turn/interrupt");
        assert_eq!(interrupt["params"]["threadId"], "th-1");
        assert_eq!(interrupt["params"]["turnId"], "tu-1");

        let models = parse(&INSTANCE.models_request_line());
        assert_eq!(models["method"], "model/list");
    }
}
