//! Pi provider: launches Pi in RPC mode (`pi --mode rpc`) and speaks its
//! JSONL protocol (docs `rpc.md`, `json.md`, `rpc-commands.md`).

pub mod adapter;
pub mod history;

use std::path::Path;

use serde_json::{Value, json};

use super::events::{
    AttachmentKind, EffortOption, EffortState, InputAttachment, ModelInfo, PermissionMode,
};
use super::provider::{LoadedHistory, Provider, ProviderKind, SessionAdapter, TitleInvocation};
use adapter::PiAdapter;

/// The single Pi provider instance.
pub static INSTANCE: PiProvider = PiProvider;

/// PiProvider: the `Provider` implementation for Pi.
pub struct PiProvider;

/// Launch arguments: RPC mode, optionally resuming a session by id.
pub const BASE_ARGS: &[&str] = &["--mode", "rpc"];

/// Executable: `pi` from PATH by default; tests override it with `NSH_PI_BIN`.
pub fn program() -> String {
    std::env::var("NSH_PI_BIN")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "pi".to_owned())
}

/// Launch arguments, with `--session <id>` when resuming.
pub fn launch_args(resume: Option<&str>) -> Vec<String> {
    let mut args: Vec<String> = BASE_ARGS.iter().map(|s| (*s).to_owned()).collect();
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
        let images: Vec<Value> = attachments
            .iter()
            .filter(|attachment| {
                attachment.kind == AttachmentKind::Image && attachment.data.is_some()
            })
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
        if images.is_empty() {
            return Some(encode(&json!({
                "type": "prompt",
                "message": super::provider::prompt_with_attachment_paths(text, attachments)
            })));
        }
        let path_only: Vec<InputAttachment> = attachments
            .iter()
            .filter(|attachment| {
                attachment.kind != AttachmentKind::Image || attachment.data.is_none()
            })
            .cloned()
            .collect();
        let message = super::provider::prompt_with_attachment_paths(text, &path_only);
        Some(encode(&json!({
            "type": "prompt",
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

    fn interrupt_line(&self, _session_id: Option<&str>, _turn_id: Option<&str>) -> Option<String> {
        Some(encode(&json!({ "type": "abort" })))
    }

    fn models_request_line(&self) -> String {
        encode(&json!({ "type": "get_available_models" }))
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
    fn launch_args_use_rpc_mode_and_optional_session() {
        let args = launch_args(None);
        assert_eq!(args, vec!["--mode".to_owned(), "rpc".to_owned()]);
        assert!(!args.contains(&"--session".to_owned()));

        let resumed = launch_args(Some("sess-1"));
        let pos = resumed.iter().position(|a| a == "--session").unwrap();
        assert_eq!(resumed[pos + 1], "sess-1");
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
