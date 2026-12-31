//! Codex provider: launches `codex app-server` and speaks its JSON-RPC
//! protocol over stdio JSONL (initialize, thread/start|resume, turn/start,
//! model/list, turn/interrupt, approval server requests).

pub mod adapter;
pub mod history;
pub mod quota;

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};

use super::events::{InputAttachment, ModelInfo, PermissionMode};
use super::provider::{
    LaunchConfig, LoadedHistory, Provider, ProviderKind, QuestionAnswer, SessionAdapter, SteerMode,
    TitleInvocation,
};
use adapter::CodexAdapter;

/// The single Codex provider instance.
pub static INSTANCE: CodexProvider = CodexProvider;

/// CodexProvider: the `Provider` implementation for Codex.
pub struct CodexProvider;

/// Launch arguments: the JSON-RPC app server over stdio.
pub const BASE_ARGS: &[&str] = &["app-server"];

/// Executable: `codex` from PATH by default; tests override it with `NSH_CODEX_BIN`.
pub fn program() -> String {
    crate::env_overrides::var("NSH_CODEX_BIN")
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

/// JSON-RPC handshake lines shared by sessions and the catalog probe.
fn initialize_lines() -> Vec<String> {
    let initialize = json!({
        "jsonrpc": "2.0",
        "id": request_id("initialize"),
        "method": "initialize",
        "params": {
            "clientInfo": {
                "name": "peno",
                "title": "Peno",
                "version": env!("CARGO_PKG_VERSION"),
            },
            "capabilities": {
                "experimentalApi": true,
                "requestAttestation": false,
            },
        },
    });
    let initialized = json!({ "jsonrpc": "2.0", "method": "initialized" });
    vec![encode(&initialize), encode(&initialized)]
}

fn params_with_model(mut params: Value, model: Option<&ModelInfo>, effort: Option<&str>) -> Value {
    if let Some(model) = model {
        params["model"] = json!(model.id);
    }
    if let Some(effort) = effort.filter(|effort| !effort.is_empty()) {
        params["effort"] = json!(effort);
    }
    params
}

fn permission_policy(permission_mode: PermissionMode) -> Value {
    match permission_mode {
        PermissionMode::Ask | PermissionMode::AcceptEdits => json!({
            "approvalPolicy": "on-request",
            "sandbox": "read-only",
            "approvalsReviewer": "user",
        }),
        PermissionMode::Auto => json!({
            "approvalPolicy": "on-request",
            "sandbox": "workspace-write",
            "approvalsReviewer": "auto_review",
        }),
        PermissionMode::FullAccess => json!({
            "approvalPolicy": "never",
            "sandbox": "danger-full-access",
        }),
    }
}

fn with_permission_policy(mut params: Value, permission_mode: PermissionMode) -> Value {
    let policy = permission_policy(permission_mode);
    if let (Some(target), Some(policy)) = (params.as_object_mut(), policy.as_object()) {
        for (key, value) in policy {
            target.insert(key.clone(), value.clone());
        }
    }
    params
}

const PERMISSION_MODES: &[PermissionMode] = &[
    PermissionMode::Ask,
    PermissionMode::Auto,
    PermissionMode::FullAccess,
];

impl Provider for CodexProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Codex
    }

    fn program(&self) -> String {
        program()
    }

    fn launch_args(
        &self,
        _resume: Option<&str>,
        _effort: Option<&str>,
        _permission_mode: PermissionMode,
    ) -> Vec<String> {
        launch_args()
    }

    fn permission_modes(&self) -> &'static [PermissionMode] {
        PERMISSION_MODES
    }

    fn switches_permission_mode_live(&self) -> bool {
        true
    }

    fn set_permission_mode_line(
        &self,
        session_id: Option<&str>,
        _config_id: Option<&str>,
        mode: PermissionMode,
    ) -> Option<(String, String)> {
        let thread_id = session_id?;
        let id = request_id("settings-update");
        let mut params = json!({ "threadId": thread_id });
        match mode {
            PermissionMode::Ask | PermissionMode::AcceptEdits => {
                params["approvalPolicy"] = json!("on-request");
                params["approvalsReviewer"] = json!("user");
                params["sandboxPolicy"] = json!({ "type": "readOnly" });
            }
            PermissionMode::Auto => {
                params["approvalPolicy"] = json!("on-request");
                params["approvalsReviewer"] = json!("auto_review");
                params["sandboxPolicy"] = json!({ "type": "workspaceWrite" });
            }
            PermissionMode::FullAccess => {
                params["approvalPolicy"] = json!("never");
                params["sandboxPolicy"] = json!({ "type": "dangerFullAccess" });
            }
        }
        let line = encode(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "thread/settings/update",
            "params": params,
        }));
        Some((id, line))
    }

    fn adapter(&self, _resume: Option<&str>) -> Box<dyn SessionAdapter> {
        Box::new(CodexAdapter::new())
    }

    fn catalog_initial_lines(
        &self,
        _cwd: &Path,
        _permission_mode: PermissionMode,
        _launch: &LaunchConfig,
    ) -> Vec<String> {
        initialize_lines()
    }

    fn initial_lines(
        &self,
        cwd: &Path,
        resume: Option<&str>,
        model: Option<&ModelInfo>,
        permission_mode: PermissionMode,
    ) -> Vec<String> {
        let open_thread = match resume {
            Some(thread_id) => json!({
                "jsonrpc": "2.0",
                "id": request_id("thread-resume"),
                "method": "thread/resume",
                "params": params_with_model(
                    with_permission_policy(
                        json!({ "threadId": thread_id }),
                        permission_mode,
                    ),
                    model,
                    None,
                ),
            }),
            None => json!({
                "jsonrpc": "2.0",
                "id": request_id("thread-start"),
                "method": "thread/start",
                "params": params_with_model(
                    with_permission_policy(
                        json!({ "cwd": cwd.to_string_lossy() }),
                        permission_mode,
                    ),
                    model,
                    None,
                ),
            }),
        };
        let mut lines = initialize_lines();
        lines.push(encode(&open_thread));
        lines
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

    fn question_line(&self, answer: &QuestionAnswer<'_>) -> Option<String> {
        let raw_id = answer.raw_id?;
        let mut answers = serde_json::Map::new();
        if let Some(entries) = answer.answers {
            for (key, value) in entries {
                let values: Vec<Value> = match value {
                    Value::String(text) if !text.is_empty() => vec![json!(text)],
                    Value::Array(items) => items
                        .iter()
                        .filter_map(Value::as_str)
                        .filter(|item| !item.is_empty())
                        .map(|item| json!(item))
                        .collect(),
                    _ => Vec::new(),
                };
                if !values.is_empty() {
                    answers.insert(key.clone(), json!({ "answers": values }));
                }
            }
        }
        Some(encode(&json!({
            "jsonrpc": "2.0",
            "id": raw_id,
            "result": { "answers": Value::Object(answers) },
        })))
    }

    fn steer_mode(&self) -> SteerMode {
        SteerMode::Acknowledged
    }

    fn steer_line_with_attachments(
        &self,
        text: &str,
        attachments: &[InputAttachment],
        session_id: Option<&str>,
        turn_id: Option<&str>,
        _model: Option<&ModelInfo>,
        _effort: Option<&str>,
    ) -> Option<String> {
        let thread_id = session_id?;
        let turn_id = turn_id?;
        let prompt = super::provider::prompt_with_attachment_paths(text, attachments);
        Some(encode(&json!({
            "jsonrpc": "2.0",
            "id": request_id("steer"),
            "method": "turn/steer",
            "params": {
                "threadId": thread_id,
                "expectedTurnId": turn_id,
                "input": [{ "type": "text", "text": prompt }],
            },
        })))
    }

    fn interrupt_line(&self, session_id: Option<&str>, turn_id: Option<&str>) -> Option<String> {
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

    fn title_invocation(
        &self,
        system: &str,
        user: &str,
        model: Option<&ModelInfo>,
        output_file: &str,
    ) -> Option<TitleInvocation> {
        let mut args = vec![
            "exec".to_owned(),
            "--ephemeral".to_owned(),
            "--skip-git-repo-check".to_owned(),
            "--sandbox".to_owned(),
            "read-only".to_owned(),
            "--color".to_owned(),
            "never".to_owned(),
            "--config".to_owned(),
            "approval_policy=\"never\"".to_owned(),
            "--config".to_owned(),
            "model_reasoning_effort=\"low\"".to_owned(),
        ];
        if let Some(model) = model {
            args.push("--model".to_owned());
            args.push(model.id.clone());
        }
        args.push("--output-last-message".to_owned());
        args.push(output_file.to_owned());
        args.push("-".to_owned());
        Some(TitleInvocation {
            args,
            stdin: Some(format!("{system}\n\n{user}")),
            read_output_file: true,
        })
    }

    fn list_sessions(&self, cwd: &Path) -> Vec<String> {
        history::list_sessions(cwd)
    }

    fn recent_sessions(&self, cwd: &Path, limit: usize) -> Vec<String> {
        history::list_sessions_limited(cwd, limit)
    }

    fn load_history(&self, cwd: &Path, session_id: &str) -> Option<LoadedHistory> {
        history::load_session_history(cwd, session_id)
    }

    fn session_usage(
        &self,
        cwd: &Path,
        session_id: &str,
    ) -> Option<crate::agent::provider::HistoryUsage> {
        history::load_session_usage(cwd, session_id)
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
        let lines = INSTANCE.initial_lines(
            Path::new("/example/project"),
            None,
            None,
            PermissionMode::Ask,
        );
        assert_eq!(lines.len(), 3);
        let initialize = parse(&lines[0]);
        assert_eq!(initialize["method"], "initialize");
        assert_eq!(initialize["params"]["clientInfo"]["name"], "peno");
        assert_eq!(
            initialize["params"]["capabilities"]["experimentalApi"],
            true
        );
        let initialized = parse(&lines[1]);
        assert_eq!(initialized["method"], "initialized");
        let start = parse(&lines[2]);
        assert_eq!(start["method"], "thread/start");
        assert_eq!(start["params"]["cwd"], "/example/project");
        assert_eq!(start["params"]["approvalPolicy"], "on-request");
        assert_eq!(start["params"]["sandbox"], "read-only");
        assert_eq!(start["params"]["approvalsReviewer"], "user");

        let model = ModelInfo {
            id: "gpt-x".to_owned(),
            provider: None,
            name: "GPT X".to_owned(),
            resolved: None,
            context_window: None,
            credit_multiplier: None,
            reasoning_efforts: Vec::new(),
            default_effort: None,
            is_default: false,
        };
        let resumed = INSTANCE.initial_lines(
            Path::new("/example/project"),
            Some("th-1"),
            Some(&model),
            PermissionMode::FullAccess,
        );
        let resume = parse(&resumed[2]);
        assert_eq!(resume["method"], "thread/resume");
        assert_eq!(resume["params"]["threadId"], "th-1");
        assert_eq!(resume["params"]["model"], "gpt-x");
        assert_eq!(resume["params"]["approvalPolicy"], "never");
        assert_eq!(resume["params"]["sandbox"], "danger-full-access");
        assert!(resume["params"].get("approvalsReviewer").is_none());
    }

    #[test]
    fn request_user_input_answers_nest_as_answer_arrays() {
        let raw_id = json!(42);
        let input = json!({"questions": [{"id": "framework"}]});
        let answers = [
            ("framework".to_owned(), json!("Vue")),
            ("features".to_owned(), json!(["TypeScript", "Rust"])),
        ];
        let line = INSTANCE
            .question_line(&QuestionAnswer {
                request_id: "42",
                raw_id: Some(&raw_id),
                input: &input,
                answers: Some(&answers),
                session_id: None,
                tool_use_id: Some("call-1"),
                via_permission: false,
            })
            .unwrap();
        let value = parse(&line);
        assert_eq!(value["id"], 42);
        assert_eq!(
            value["result"]["answers"]["framework"]["answers"],
            json!(["Vue"])
        );
        assert_eq!(
            value["result"]["answers"]["features"]["answers"],
            json!(["TypeScript", "Rust"])
        );
        let declined = INSTANCE
            .question_line(&QuestionAnswer {
                request_id: "42",
                raw_id: Some(&raw_id),
                input: &input,
                answers: None,
                session_id: None,
                tool_use_id: Some("call-1"),
                via_permission: false,
            })
            .unwrap();
        let value = parse(&declined);
        assert_eq!(value["id"], 42);
        assert_eq!(value["result"]["answers"], json!({}));
    }

    #[test]
    fn auto_permission_mode_uses_native_reviewer_policy() {
        assert_eq!(
            PERMISSION_MODES,
            &[
                PermissionMode::Ask,
                PermissionMode::Auto,
                PermissionMode::FullAccess,
            ]
        );
        let lines = INSTANCE.initial_lines(
            Path::new("/example/project"),
            None,
            None,
            PermissionMode::Auto,
        );
        let start = parse(&lines[2]);
        assert_eq!(start["method"], "thread/start");
        assert_eq!(start["params"]["approvalPolicy"], "on-request");
        assert_eq!(start["params"]["sandbox"], "workspace-write");
        assert_eq!(start["params"]["approvalsReviewer"], "auto_review");
    }

    #[test]
    fn catalog_initial_lines_skip_thread_creation() {
        let launch = LaunchConfig::default();
        let lines = INSTANCE.catalog_initial_lines(
            Path::new("/example/project"),
            PermissionMode::Ask,
            &launch,
        );
        assert_eq!(lines.len(), 2);
        assert_eq!(parse(&lines[0])["method"], "initialize");
        assert_eq!(parse(&lines[1])["method"], "initialized");
    }

    #[test]
    fn turn_start_waits_for_thread_and_carries_model() {
        assert!(
            INSTANCE
                .user_message_line("hello", None, None, None)
                .is_none()
        );

        let model = ModelInfo {
            id: "gpt-y".to_owned(),
            provider: None,
            name: "GPT Y".to_owned(),
            resolved: None,
            context_window: None,
            credit_multiplier: None,
            reasoning_efforts: Vec::new(),
            default_effort: None,
            is_default: false,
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
    fn steer_line_is_turn_steer_with_expected_turn() {
        assert!(
            INSTANCE
                .steer_line_with_attachments("hi", &[], Some("th-1"), None, None, None)
                .is_none()
        );
        let line = INSTANCE
            .steer_line_with_attachments("hi", &[], Some("th-1"), Some("tu-1"), None, None)
            .expect("steer line");
        let request = parse(&line);
        assert!(request["id"].as_str().unwrap().starts_with("steer-"));
        assert_eq!(request["method"], "turn/steer");
        assert_eq!(request["params"]["threadId"], "th-1");
        assert_eq!(request["params"]["expectedTurnId"], "tu-1");
        assert_eq!(request["params"]["input"][0]["text"], "hi");
    }

    #[test]
    fn approvals_and_interrupt_are_jsonrpc_requests() {
        let raw_id = json!(0);
        let allow = parse(&INSTANCE.allow_line("0", Some(&raw_id), &json!({})).unwrap());
        assert_eq!(allow["id"], 0);
        assert_eq!(allow["result"]["decision"], "accept");

        let deny = parse(&INSTANCE.deny_line("0", Some(&raw_id), "no").unwrap());
        assert_eq!(deny["result"]["decision"], "decline");

        assert!(INSTANCE.interrupt_line(Some("th-1"), None).is_none());
        let interrupt = parse(&INSTANCE.interrupt_line(Some("th-1"), Some("tu-1")).unwrap());
        assert_eq!(interrupt["method"], "turn/interrupt");
        assert_eq!(interrupt["params"]["threadId"], "th-1");
        assert_eq!(interrupt["params"]["turnId"], "tu-1");

        let models = parse(&INSTANCE.models_request_line());
        assert_eq!(models["method"], "model/list");
    }
}

#[cfg(test)]
mod title_tests {
    use super::*;

    #[test]
    fn title_invocation_uses_ephemeral_read_only_exec() {
        let model = ModelInfo::from_observed("gpt-mini");
        let invocation = INSTANCE
            .title_invocation("system prompt", "user prompt", Some(&model), "/tmp/out.txt")
            .expect("codex title invocation");
        assert_eq!(invocation.args.first().map(String::as_str), Some("exec"));
        for flag in [
            "--ephemeral",
            "--skip-git-repo-check",
            "--sandbox",
            "read-only",
        ] {
            assert!(invocation.args.contains(&flag.to_owned()), "{flag}");
        }
        assert!(
            invocation
                .args
                .contains(&"--output-last-message".to_owned())
        );
        assert!(invocation.args.contains(&"/tmp/out.txt".to_owned()));
        assert!(invocation.args.contains(&"gpt-mini".to_owned()));
        assert!(
            invocation
                .stdin
                .as_deref()
                .is_some_and(|text| text.contains("system prompt") && text.contains("user prompt"))
        );
        assert!(invocation.read_output_file);
    }
}
