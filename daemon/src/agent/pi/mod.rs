//! Pi provider: launches Pi in RPC mode (`pi --mode rpc`) and speaks its
//! JSONL protocol (docs `rpc.md`, `json.md`, `rpc-commands.md`).

pub mod adapter;
pub mod history;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde_json::{Value, json};

use super::events::{
    AttachmentKind, EffortOption, EffortState, InputAttachment, ModelInfo, PermissionMode,
};
use super::provider::{
    LoadedHistory, Provider, ProviderKind, QuestionAnswer, SessionAdapter, SteerMode,
    TitleInvocation,
};
use adapter::PiAdapter;

/// The single Pi provider instance.
pub static INSTANCE: PiProvider = PiProvider;

/// PiProvider: the `Provider` implementation for Pi.
pub struct PiProvider;

/// Launch arguments: RPC mode, optionally resuming a session by id.
pub const BASE_ARGS: &[&str] = &["--mode", "rpc"];

/// Executable: `pi` from PATH by default; tests override it with `NSH_PI_BIN`.
pub fn program() -> String {
    crate::env_overrides::var("NSH_PI_BIN")
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "pi".to_owned())
}

const PERMISSION_GATE_EXTENSION: &str = include_str!("permission_gate.ts");

fn permission_gate_path() -> &'static Path {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        // Content-addressed so every daemon version that ships the same gate
        // reuses one file instead of leaving a copy per process id behind.
        use sha2::{Digest, Sha256};
        let digest = Sha256::digest(PERMISSION_GATE_EXTENSION.as_bytes());
        let hash: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
        let path = std::env::temp_dir().join(format!("peno-pi-permission-gate-{hash}.ts"));
        if !path.is_file()
            && let Err(error) = std::fs::write(&path, PERMISSION_GATE_EXTENSION)
        {
            log::warn!("failed to write Pi permission-gate extension: {error}");
        }
        path
    })
}

/// Launch arguments, with the permission-gate extension and `--session <id>`
/// when resuming.
pub fn launch_args(resume: Option<&str>) -> Vec<String> {
    let mut args: Vec<String> = BASE_ARGS.iter().map(|s| (*s).to_owned()).collect();
    args.push("--extension".to_owned());
    args.push(permission_gate_path().to_string_lossy().into_owned());
    if let Some(id) = resume {
        args.push("--session".to_owned());
        args.push(id.to_owned());
    }
    args
}

pub fn efforts_request_line() -> String {
    encode(&json!({ "type": "get_available_thinking_levels" }))
}

fn encode(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

fn pi_message(text: &str, attachments: &[InputAttachment]) -> (String, Vec<Value>) {
    let images: Vec<Value> = attachments
        .iter()
        .filter(|attachment| attachment.kind == AttachmentKind::Image && attachment.data.is_some())
        .filter_map(|attachment| {
            attachment.data.as_ref().map(|data| {
                json!({
                    "type": "image",
                    "data": super::provider::base64_encode(data),
                    "mimeType": attachment.mime,
                })
            })
        })
        .collect();
    let path_only: Vec<InputAttachment> = attachments
        .iter()
        .filter(|attachment| attachment.kind != AttachmentKind::Image || attachment.data.is_none())
        .cloned()
        .collect();
    let message = super::provider::prompt_with_attachment_paths(text, &path_only);
    (message, images)
}

impl Provider for PiProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Pi
    }

    fn program(&self) -> String {
        program()
    }

    fn launch_args(
        &self,
        resume: Option<&str>,
        _effort: Option<&str>,
        _permission_mode: PermissionMode,
    ) -> Vec<String> {
        launch_args(resume)
    }

    /// Pi has no approval protocol yet, so there is no permission selector.
    fn permission_modes(&self) -> &'static [PermissionMode] {
        &[]
    }

    fn adapter(&self, _resume: Option<&str>) -> Box<dyn SessionAdapter> {
        Box::new(PiAdapter::new())
    }

    fn initial_lines(
        &self,
        _cwd: &Path,
        _resume: Option<&str>,
        _model: Option<&ModelInfo>,
        _permission_mode: PermissionMode,
    ) -> Vec<String> {
        // RPC mode has no session header record; ask for the current state so
        // we learn the session id (and model) right after startup.
        vec![
            encode(&json!({ "type": "get_state" })),
            efforts_request_line(),
        ]
    }

    fn user_message_line(
        &self,
        text: &str,
        _session_id: Option<&str>,
        _model: Option<&ModelInfo>,
        _effort: Option<&str>,
    ) -> Option<String> {
        Some(encode(&json!({ "type": "prompt", "message": text })))
    }

    fn user_message_line_with_attachments(
        &self,
        text: &str,
        attachments: &[InputAttachment],
        _session_id: Option<&str>,
        _model: Option<&ModelInfo>,
        _effort: Option<&str>,
    ) -> Option<String> {
        let (message, images) = pi_message(text, attachments);
        if images.is_empty() {
            return Some(encode(&json!({
                "type": "prompt",
                "message": message
            })));
        }
        Some(encode(&json!({
            "type": "prompt",
            "message": message,
            "images": images,
        })))
    }

    fn steer_mode(&self) -> SteerMode {
        SteerMode::Acknowledged
    }

    fn steer_line_with_attachments(
        &self,
        text: &str,
        attachments: &[InputAttachment],
        _session_id: Option<&str>,
        _turn_id: Option<&str>,
        _model: Option<&ModelInfo>,
        _effort: Option<&str>,
    ) -> Option<String> {
        let (message, images) = pi_message(text, attachments);
        if images.is_empty() {
            return Some(encode(&json!({ "type": "steer", "message": message })));
        }
        Some(encode(&json!({
            "type": "steer",
            "message": message,
            "images": images,
        })))
    }

    fn commands_request_line(&self) -> Option<String> {
        Some(encode(&json!({ "type": "get_commands" })))
    }

    fn allow_line(
        &self,
        _request_id: &str,
        _raw_id: Option<&Value>,
        _input: &Value,
    ) -> Option<String> {
        // Pi's built-in tools do not ask for per-call approval.
        None
    }

    fn deny_line(
        &self,
        _request_id: &str,
        _raw_id: Option<&Value>,
        _message: &str,
    ) -> Option<String> {
        None
    }

    fn question_line(&self, answer: &QuestionAnswer<'_>) -> Option<String> {
        let raw_id = answer.raw_id?;
        let (id, method) = match raw_id {
            Value::Object(map) if map.contains_key("id") => (
                map.get("id")?.clone(),
                map.get("method")
                    .and_then(Value::as_str)
                    .unwrap_or("select"),
            ),
            other => (other.clone(), "select"),
        };
        let Some(answers) = answer.answers else {
            return Some(encode(&json!({
                "type": "extension_ui_response",
                "id": id,
                "cancelled": true
            })));
        };
        let value = answers
            .first()
            .and_then(|(_, value)| value.as_str())
            .unwrap_or("");
        if method == "confirm" {
            return Some(encode(&json!({
                "type": "extension_ui_response",
                "id": id,
                "confirmed": value == "true"
            })));
        }
        Some(encode(&json!({
            "type": "extension_ui_response",
            "id": id,
            "value": value
        })))
    }

    fn interrupt_line(&self, _session_id: Option<&str>, _turn_id: Option<&str>) -> Option<String> {
        Some(encode(&json!({ "type": "abort" })))
    }

    fn models_request_line(&self) -> String {
        encode(&json!({ "type": "get_available_models" }))
    }

    fn turn_usage_is_cumulative(&self) -> bool {
        true
    }

    fn set_model_line(&self, _session_id: Option<&str>, model: &ModelInfo) -> Option<String> {
        Some(encode(&json!({
            "type": "set_model",
            "provider": model.provider.clone().unwrap_or_default(),
            "modelId": model.id,
        })))
    }

    fn set_reasoning_effort_line(
        &self,
        _session_id: Option<&str>,
        _config_id: Option<&str>,
        effort: &str,
    ) -> Option<String> {
        Some(encode(&json!({
            "type": "set_thinking_level",
            "level": effort,
        })))
    }

    fn efforts_request_line(&self) -> Option<String> {
        Some(efforts_request_line())
    }

    fn default_effort_state(&self) -> EffortState {
        EffortState {
            options: ["off", "minimal", "low", "medium", "high", "xhigh", "max"]
                .into_iter()
                .map(|id| EffortOption {
                    id: id.to_owned(),
                    label: id.to_owned(),
                })
                .collect(),
            selected: None,
            allow_default: false,
            config_id: None,
        }
    }

    fn title_invocation(
        &self,
        system: &str,
        user: &str,
        model: Option<&ModelInfo>,
        _output_file: &str,
    ) -> Option<TitleInvocation> {
        let mut args = vec![
            "--print".to_owned(),
            "--mode".to_owned(),
            "text".to_owned(),
            "--no-session".to_owned(),
            "--no-tools".to_owned(),
            "--system-prompt".to_owned(),
            system.to_owned(),
        ];
        if let Some(model) = model {
            args.push("--model".to_owned());
            args.push(match &model.provider {
                Some(provider) => format!("{provider}/{}", model.id),
                None => model.id.clone(),
            });
        }
        args.push("--".to_owned());
        args.push(user.to_owned());
        Some(TitleInvocation {
            args,
            stdin: None,
            read_output_file: false,
        })
    }

    fn list_sessions(&self, cwd: &Path) -> Vec<String> {
        history::list_sessions(cwd)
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

    #[test]
    fn launch_args_use_rpc_mode_permission_gate_and_optional_session() {
        let args = launch_args(None);
        assert_eq!(&args[..2], ["--mode".to_owned(), "rpc".to_owned()]);
        let extension = args.iter().position(|a| a == "--extension").unwrap();
        let path = PathBuf::from(&args[extension + 1]);
        assert!(path.is_file(), "permission gate extension exists: {path:?}");
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("tool_call"),
            "permission gate extension handles tool_call"
        );
        assert!(!args.contains(&"--session".to_owned()));

        let resumed = launch_args(Some("sess-1"));
        let pos = resumed.iter().position(|a| a == "--session").unwrap();
        assert_eq!(resumed[pos + 1], "sess-1");
    }

    #[test]
    fn extension_ui_responses_match_request_shapes() {
        let select_id = json!("ext-1");
        let select = INSTANCE
            .question_line(&QuestionAnswer {
                request_id: "ext-1",
                raw_id: Some(&select_id),
                input: &json!({}),
                answers: Some(&[("value".to_owned(), json!("Allow once"))]),
                session_id: None,
                tool_use_id: None,
                via_permission: false,
            })
            .unwrap();
        let value: Value = serde_json::from_str(&select).unwrap();
        assert_eq!(value["type"], "extension_ui_response");
        assert_eq!(value["id"], "ext-1");
        assert_eq!(value["value"], "Allow once");

        let cancelled = INSTANCE
            .question_line(&QuestionAnswer {
                request_id: "ext-1",
                raw_id: Some(&select_id),
                input: &json!({}),
                answers: None,
                session_id: None,
                tool_use_id: None,
                via_permission: false,
            })
            .unwrap();
        let value: Value = serde_json::from_str(&cancelled).unwrap();
        assert_eq!(value["type"], "extension_ui_response");
        assert_eq!(value["cancelled"], true);

        let confirm_id = json!({"id": "ext-2", "method": "confirm"});
        let confirm = INSTANCE
            .question_line(&QuestionAnswer {
                request_id: "ext-2",
                raw_id: Some(&confirm_id),
                input: &json!({}),
                answers: Some(&[("confirm".to_owned(), json!("true"))]),
                session_id: None,
                tool_use_id: None,
                via_permission: false,
            })
            .unwrap();
        let value: Value = serde_json::from_str(&confirm).unwrap();
        assert_eq!(value["type"], "extension_ui_response");
        assert_eq!(value["id"], "ext-2");
        assert_eq!(value["confirmed"], true);
    }

    #[test]
    fn steer_line_matches_rpc_shape() {
        let plain: Value = serde_json::from_str(
            &INSTANCE
                .steer_line_with_attachments("hi", &[], None, None, None, None)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(plain["type"], "steer");
        assert_eq!(plain["message"], "hi");
        assert!(plain.get("images").is_none());
        let image = InputAttachment {
            name: "shot.png".to_owned(),
            mime: "image/png".to_owned(),
            kind: AttachmentKind::Image,
            path: None,
            data: Some(vec![1, 2, 3]),
        };
        let with_image: Value = serde_json::from_str(
            &INSTANCE
                .steer_line_with_attachments("look", &[image], None, None, None, None)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(with_image["type"], "steer");
        assert_eq!(with_image["images"][0]["data"], "AQID");
    }

    #[test]
    fn wire_lines_match_rpc_protocol() {
        let prompt: Value = serde_json::from_str(
            &INSTANCE
                .user_message_line("hello", None, None, None)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(prompt["type"], "prompt");
        assert_eq!(prompt["message"], "hello");

        let abort: Value =
            serde_json::from_str(&INSTANCE.interrupt_line(None, None).unwrap()).unwrap();
        assert_eq!(abort["type"], "abort");

        let initial = INSTANCE.initial_lines(Path::new("/tmp"), None, None, PermissionMode::Ask);
        assert_eq!(initial.len(), 2);
        let state: Value = serde_json::from_str(&initial[0]).unwrap();
        assert_eq!(state["type"], "get_state");
        let levels: Value = serde_json::from_str(&initial[1]).unwrap();
        assert_eq!(levels["type"], "get_available_thinking_levels");

        let models: Value = serde_json::from_str(&INSTANCE.models_request_line()).unwrap();
        assert_eq!(models["type"], "get_available_models");

        let model = ModelInfo {
            id: "m2".to_owned(),
            provider: Some("p".to_owned()),
            name: "M2".to_owned(),
            resolved: None,
            context_window: None,
            credit_multiplier: None,
            reasoning_efforts: Vec::new(),
            default_effort: None,
            is_default: false,
        };
        let set_model: Value =
            serde_json::from_str(&INSTANCE.set_model_line(None, &model).unwrap()).unwrap();
        assert_eq!(set_model["type"], "set_model");
        assert_eq!(set_model["provider"], "p");
        assert_eq!(set_model["modelId"], "m2");

        let effort: Value = serde_json::from_str(
            &INSTANCE
                .set_reasoning_effort_line(None, None, "high")
                .unwrap(),
        )
        .unwrap();
        assert_eq!(effort["type"], "set_thinking_level");
        assert_eq!(effort["level"], "high");
    }
}

#[cfg(test)]
mod title_tests {
    use super::*;

    #[test]
    fn title_invocation_disables_tools_and_sessions() {
        let mut model = ModelInfo::from_observed("fake-pi-model");
        model.provider = Some("fake".to_owned());
        let invocation = INSTANCE
            .title_invocation("system prompt", "user prompt", Some(&model), "/tmp/out")
            .expect("pi title invocation");
        for flag in ["--print", "--no-session", "--no-tools", "--system-prompt"] {
            assert!(invocation.args.contains(&flag.to_owned()), "{flag}");
        }
        assert!(
            invocation
                .args
                .windows(2)
                .any(|w| w == ["--model", "fake/fake-pi-model"])
        );
        assert!(invocation.args.contains(&"user prompt".to_owned()));
    }
}
