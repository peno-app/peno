//! Qoder provider: launches `qodercli --acp` and speaks ACP over stdio.

pub mod history;
pub mod quota;

use std::path::Path;

use serde_json::{Value, json};

use super::acp::{AcpAdapter, AcpFlavor, protocol};
use super::events::{InputAttachment, ModelInfo, PermissionMode};
use super::provider::{
    LoadedHistory, PermissionAnswer, Provider, ProviderKind, QuestionAnswer, SessionAdapter,
    TitleInvocation,
};

pub static INSTANCE: QoderProvider = QoderProvider;

pub struct QoderProvider;

/// ACP server; starts in the default (ask) mode and switches permission mode
/// through session config options after the session id is known.
pub const BASE_ARGS: &[&str] = &["--acp", "--permission-mode", "default"];

const PERMISSION_MODES: &[PermissionMode] = &[
    PermissionMode::Ask,
    PermissionMode::AcceptEdits,
    PermissionMode::Auto,
    PermissionMode::FullAccess,
];

/// Raw ACP mode ids advertised by Qoder, mapped to neutral modes. Don't Ask
/// refuses instead of prompting and stays out of the product's four modes.
pub(crate) fn permission_mode_from_agent(value: &str) -> Option<PermissionMode> {
    match value {
        "default" => Some(PermissionMode::Ask),
        "acceptEdits" | "accept_edits" => Some(PermissionMode::AcceptEdits),
        "auto" => Some(PermissionMode::Auto),
        "yolo" | "bypass_permissions" | "bypassPermissions" => Some(PermissionMode::FullAccess),
        _ => None,
    }
}

pub(crate) fn permission_mode_to_agent(mode: PermissionMode) -> Option<&'static str> {
    match mode {
        PermissionMode::Ask => Some("default"),
        PermissionMode::AcceptEdits => Some("acceptEdits"),
        PermissionMode::Auto => Some("auto"),
        PermissionMode::FullAccess => Some("yolo"),
    }
}

/// Executable: `qodercli` from PATH by default; tests override with `NSH_QODER_BIN`.
pub fn program() -> String {
    std::env::var("NSH_QODER_BIN")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "qodercli".to_owned())
}

pub fn launch_args() -> Vec<String> {
    BASE_ARGS.iter().map(|arg| (*arg).to_owned()).collect()
}

impl Provider for QoderProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Qoder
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

    fn adapter(&self, resume: Option<&str>) -> Box<dyn SessionAdapter> {
        Box::new(
            AcpAdapter::for_resume(AcpFlavor::Qoder, resume)
                .with_permission_modes(permission_mode_from_agent),
        )
    }

    fn initial_lines(
        &self,
        cwd: &Path,
        resume: Option<&str>,
        _model: Option<&ModelInfo>,
        _permission_mode: PermissionMode,
    ) -> Vec<String> {
        let _ = (cwd, resume);
        vec![protocol::initialize_line_with_capabilities(json!({
            "fs": { "readTextFile": false, "writeTextFile": false },
            "elicitation": { "form": {} }
        }))]
    }

    fn session_open_line(&self, cwd: &Path, resume: Option<&str>) -> Option<String> {
        Some(match resume {
            Some(id) => protocol::session_load_line(cwd, id),
            None => protocol::session_new_line(cwd),
        })
    }

    fn user_message_line(
        &self,
        text: &str,
        session_id: Option<&str>,
        _model: Option<&ModelInfo>,
        _effort: Option<&str>,
    ) -> Option<String> {
        Some(protocol::prompt_line(session_id?, text))
    }

    fn user_message_line_with_attachments(
        &self,
        text: &str,
        attachments: &[InputAttachment],
        session_id: Option<&str>,
        _model: Option<&ModelInfo>,
        _effort: Option<&str>,
    ) -> Option<String> {
        Some(protocol::prompt_line_with_attachments(
            session_id?,
            text,
            attachments,
        ))
    }

    fn allow_line(
        &self,
        _request_id: &str,
        _raw_id: Option<&Value>,
        _input: &Value,
    ) -> Option<String> {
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

    fn permission_line(&self, answer: &PermissionAnswer<'_>) -> Option<String> {
        let raw_id = answer.raw_id?;
        let option_id =
            protocol::resolve_option(answer.options, answer.selected, answer.allow, answer.always);
        Some(protocol::permission_response_line(
            raw_id,
            option_id.as_deref(),
        ))
    }

    fn question_line(&self, answer: &QuestionAnswer<'_>) -> Option<String> {
        let raw_id = answer.raw_id?;
        Some(protocol::elicitation_response_line(raw_id, answer.answers))
    }

    fn interrupt_line(&self, session_id: Option<&str>, _turn_id: Option<&str>) -> Option<String> {
        Some(protocol::cancel_line(session_id?))
    }

    fn models_request_line(&self) -> String {
        String::new()
    }

    fn set_reasoning_effort_line(
        &self,
        session_id: Option<&str>,
        config_id: Option<&str>,
        effort: &str,
    ) -> Option<String> {
        Some(protocol::set_config_option_line(
            session_id?,
            config_id.unwrap_or("reasoning_effort"),
            effort,
        ))
    }

    fn set_permission_mode_line(
        &self,
        session_id: Option<&str>,
        config_id: Option<&str>,
        mode: PermissionMode,
    ) -> Option<(String, String)> {
        let session_id = session_id?;
        let value = permission_mode_to_agent(mode)?;
        Some(match config_id {
            Some(config_id) => {
                protocol::set_permission_mode_config_line(session_id, config_id, value)
            }
            None => protocol::set_permission_mode_mode_line(session_id, value),
        })
    }

    fn set_model_line(&self, session_id: Option<&str>, model: &ModelInfo) -> Option<String> {
        Some(protocol::set_model_line(session_id?, &model.id))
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
            "--output-format".to_owned(),
            "text".to_owned(),
            "--no-session-persistence".to_owned(),
            "--system-prompt".to_owned(),
            system.to_owned(),
            "--max-output-tokens".to_owned(),
            "96".to_owned(),
        ];
        if let Some(model) = model {
            args.push("--model".to_owned());
            args.push(model.id.clone());
        }
        args.push("--tools".to_owned());
        args.push(String::new());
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
    fn launch_args_use_acp_and_default_permission_mode() {
        let args = launch_args();
        assert_eq!(args, vec!["--acp", "--permission-mode", "default"]);
        assert!(!args.contains(&"--verbose".to_owned()));
        assert!(!args.contains(&"--permission-prompt-tool".to_owned()));
    }

    #[test]
    fn permission_modes_map_to_qoder_native_values() {
        assert_eq!(
            permission_mode_from_agent("yolo"),
            Some(PermissionMode::FullAccess)
        );
        assert_eq!(
            permission_mode_from_agent("acceptEdits"),
            Some(PermissionMode::AcceptEdits)
        );
        assert_eq!(permission_mode_from_agent("dontAsk"), None);
        let (_, line) = INSTANCE
            .set_permission_mode_line(Some("sid-1"), Some("mode"), PermissionMode::FullAccess)
            .unwrap();
        assert!(line.contains("\"session/set_config_option\""), "{line}");
        assert!(line.contains("\"configId\":\"mode\""), "{line}");
        assert!(line.contains("\"value\":\"yolo\""), "{line}");
        assert!(!line.contains("bypass_permissions"), "{line}");
        let (_, fallback) = INSTANCE
            .set_permission_mode_line(Some("sid-1"), None, PermissionMode::AcceptEdits)
            .unwrap();
        assert!(fallback.contains("\"session/set_mode\""), "{fallback}");
        assert!(
            fallback.contains("\"modeId\":\"acceptEdits\""),
            "{fallback}"
        );
    }

    #[test]
    fn effort_line_uses_the_reported_config_id() {
        let line = INSTANCE
            .set_reasoning_effort_line(Some("sid-1"), Some("custom_effort"), "high")
            .unwrap();
        assert!(line.contains("\"configId\":\"custom_effort\""), "{line}");
        assert!(line.contains("\"value\":\"high\""), "{line}");
        let fallback = INSTANCE
            .set_reasoning_effort_line(Some("sid-1"), None, "low")
            .unwrap();
        assert!(
            fallback.contains("\"configId\":\"reasoning_effort\""),
            "{fallback}"
        );
    }

    #[test]
    fn handshake_advertises_elicitation_form_and_answers_questions() {
        let initial = INSTANCE.initial_lines(Path::new("/tmp"), None, None, PermissionMode::Ask);
        let value: Value = serde_json::from_str(&initial[0]).unwrap();
        assert_eq!(
            value["params"]["clientCapabilities"]["elicitation"]["form"],
            json!({})
        );
        let raw_id = json!("elic-1");
        let answers = [("q0".to_owned(), json!("Vue"))];
        let line = INSTANCE
            .question_line(&QuestionAnswer {
                request_id: "elic-1",
                raw_id: Some(&raw_id),
                input: &json!({}),
                answers: Some(&answers),
                session_id: None,
                tool_use_id: None,
                via_permission: false,
            })
            .unwrap();
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["id"], "elic-1");
        assert_eq!(value["result"]["action"], "accept");
        assert_eq!(value["result"]["content"]["q0"], "Vue");
        let declined = INSTANCE
            .question_line(&QuestionAnswer {
                request_id: "elic-1",
                raw_id: Some(&raw_id),
                input: &json!({}),
                answers: None,
                session_id: None,
                tool_use_id: None,
                via_permission: false,
            })
            .unwrap();
        let value: Value = serde_json::from_str(&declined).unwrap();
        assert_eq!(value["result"]["action"], "decline");
    }

    #[test]
    fn handshake_splits_initialize_from_session_open() {
        let cwd = Path::new("/tmp/project");
        let initial = INSTANCE.initial_lines(cwd, None, None, PermissionMode::Ask);
        assert_eq!(initial.len(), 1);
        assert!(initial[0].contains("\"method\":\"initialize\""));
        let fresh = INSTANCE.session_open_line(cwd, None).unwrap();
        assert!(fresh.contains("\"method\":\"session/new\""));
        assert!(fresh.contains("/tmp/project"));
        let resumed = INSTANCE.session_open_line(cwd, Some("sid-1")).unwrap();
        assert!(resumed.contains("\"method\":\"session/load\""));
        assert!(resumed.contains("sid-1"));
    }
}

#[cfg(test)]
mod title_tests {
    use super::*;

    #[test]
    fn title_invocation_is_tool_free_and_ephemeral() {
        let invocation = INSTANCE
            .title_invocation("system prompt", "user prompt", None, "/tmp/out")
            .expect("title invocation");
        for flag in [
            "--print",
            "--output-format",
            "--no-session-persistence",
            "--system-prompt",
            "--tools",
        ] {
            assert!(invocation.args.contains(&flag.to_owned()), "{flag}");
        }
        assert!(invocation.args.contains(&"user prompt".to_owned()));
    }
}
