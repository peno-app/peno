//! Antigravity provider: launches `agy acp` and speaks ACP over stdio.

pub mod history;
pub mod quota;

use std::path::Path;

use serde_json::Value;

use super::acp::{AcpAdapter, AcpFlavor, protocol};
use super::events::{InputAttachment, ModelInfo, PermissionMode};
use super::provider::{
    LaunchConfig, LoadedHistory, PermissionAnswer, Provider, ProviderKind, QuestionAnswer,
    SessionAdapter,
};

pub static INSTANCE: AntigravityProvider = AntigravityProvider;

pub struct AntigravityProvider;

/// ACP server over stdio.
pub const BASE_ARGS: &[&str] = &["acp"];

const PERMISSION_MODES: &[PermissionMode] = &[
    PermissionMode::Ask,
    PermissionMode::AcceptEdits,
    PermissionMode::Auto,
    PermissionMode::FullAccess,
];

/// Raw ACP mode ids advertised by Antigravity, mapped to neutral modes.
pub(crate) fn permission_mode_from_agent(value: &str) -> Option<PermissionMode> {
    match value {
        "default" | "ask" => Some(PermissionMode::Ask),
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

/// Executable: `agy` from PATH by default; tests override with `NSH_ANTIGRAVITY_BIN`.
pub fn program() -> String {
    std::env::var("NSH_ANTIGRAVITY_BIN")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "agy".to_owned())
}

pub fn launch_args() -> Vec<String> {
    BASE_ARGS.iter().map(|arg| (*arg).to_owned()).collect()
}

/// ACP `authenticate` method used when a Gemini API key is available.
fn auth_method_for(launch: &LaunchConfig) -> Option<&'static str> {
    let explicit_key = launch
        .env_pairs()
        .into_iter()
        .any(|(key, value)| key == "GEMINI_API_KEY" && !value.trim().is_empty());
    let ambient_key = std::env::var("GEMINI_API_KEY")
        .ok()
        .is_some_and(|value| !value.trim().is_empty());
    (explicit_key || ambient_key).then_some("gemini-api-key")
}

impl Provider for AntigravityProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Antigravity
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
        self.adapter_for(resume, &LaunchConfig::default())
    }

    fn adapter_for(&self, resume: Option<&str>, launch: &LaunchConfig) -> Box<dyn SessionAdapter> {
        let mut adapter = AcpAdapter::for_resume(AcpFlavor::Antigravity, resume)
            .with_permission_modes(permission_mode_from_agent);
        if let Some(method) = auth_method_for(launch) {
            adapter = adapter.with_auth(method);
        }
        Box::new(adapter)
    }

    fn initial_lines(
        &self,
        cwd: &Path,
        resume: Option<&str>,
        model: Option<&ModelInfo>,
        permission_mode: PermissionMode,
    ) -> Vec<String> {
        self.initial_lines_for(
            cwd,
            resume,
            model,
            permission_mode,
            &LaunchConfig::default(),
        )
    }

    fn initial_lines_for(
        &self,
        cwd: &Path,
        resume: Option<&str>,
        _model: Option<&ModelInfo>,
        _permission_mode: PermissionMode,
        launch: &LaunchConfig,
    ) -> Vec<String> {
        let _ = (cwd, resume);
        let mut lines = vec![protocol::initialize_line_with_elicitation()];
        if let Some(method) = auth_method_for(launch) {
            lines.push(protocol::authenticate_line(method));
        }
        lines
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
            config_id.unwrap_or("thinking_level"),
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
    fn launch_args_start_acp_server() {
        assert_eq!(launch_args(), vec!["acp"]);
    }

    #[test]
    fn handshake_splits_initialize_from_session_open() {
        let cwd = Path::new("/tmp/project");
        let initial = INSTANCE.initial_lines(cwd, None, None, PermissionMode::Ask);
        assert!(
            initial
                .first()
                .unwrap()
                .contains("\"method\":\"initialize\"")
        );
        assert!(initial.len() <= 2);
        if let Some(auth) = initial.get(1) {
            assert!(auth.contains("\"method\":\"authenticate\""));
            assert!(auth.contains("gemini-api-key"));
        }
        let fresh = INSTANCE.session_open_line(cwd, None).unwrap();
        assert!(fresh.contains("\"method\":\"session/new\""));
        let resumed = INSTANCE.session_open_line(cwd, Some("sid-1")).unwrap();
        assert!(resumed.contains("\"session/load\"") && resumed.contains("sid-1"));
    }

    #[test]
    fn explicit_launch_overrides_use_explicit_auth_and_command_prefix() {
        let launch = LaunchConfig {
            env: "GEMINI_API_KEY=test-key".to_owned(),
            ..LaunchConfig::default()
        };
        assert_eq!(auth_method_for(&launch), Some("gemini-api-key"));
        let lines =
            INSTANCE.initial_lines_for(Path::new("/tmp"), None, None, PermissionMode::Ask, &launch);
        assert!(
            lines
                .iter()
                .any(|line| line.contains("\"method\":\"authenticate\""))
        );
        assert!(lines.iter().any(|line| line.contains("gemini-api-key")));

        let command = LaunchConfig {
            command: "/tmp/wrapper --profile work".to_owned(),
            ..LaunchConfig::default()
        };
        let spec = super::super::provider::resolve_launch(
            &INSTANCE,
            &command,
            None,
            None,
            None,
            PermissionMode::Ask,
            None,
        );
        assert_eq!(spec.program, "/tmp/wrapper");
        assert_eq!(spec.args, vec!["--profile", "work", "acp"]);
        assert!(spec.env.is_empty());
    }

    #[test]
    fn handshake_advertises_elicitation_form_and_answers_questions() {
        let initial = INSTANCE.initial_lines(Path::new("/tmp"), None, None, PermissionMode::Ask);
        let value: Value = serde_json::from_str(&initial[0]).unwrap();
        assert_eq!(
            value["params"]["clientCapabilities"]["elicitation"]["form"],
            serde_json::json!({})
        );
        let raw_id = serde_json::json!("elic-agy");
        let input = serde_json::json!({});
        let answers = [("q1".to_owned(), serde_json::json!("1"))];
        let line = INSTANCE
            .question_line(&QuestionAnswer {
                request_id: "elic-agy",
                raw_id: Some(&raw_id),
                input: &input,
                answers: Some(&answers),
                session_id: None,
                tool_use_id: None,
                via_permission: false,
            })
            .unwrap();
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["id"], "elic-agy");
        assert_eq!(value["result"]["action"], "accept");
        assert_eq!(value["result"]["content"]["q1"], "1");
        let declined = INSTANCE
            .question_line(&QuestionAnswer {
                request_id: "elic-agy",
                raw_id: Some(&raw_id),
                input: &input,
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
    fn permission_modes_map_to_antigravity_native_values() {
        assert_eq!(
            PERMISSION_MODES,
            &[
                PermissionMode::Ask,
                PermissionMode::AcceptEdits,
                PermissionMode::Auto,
                PermissionMode::FullAccess,
            ]
        );
        assert_eq!(
            permission_mode_from_agent("default"),
            Some(PermissionMode::Ask)
        );
        assert_eq!(
            permission_mode_from_agent("acceptEdits"),
            Some(PermissionMode::AcceptEdits)
        );
        assert_eq!(
            permission_mode_from_agent("auto"),
            Some(PermissionMode::Auto)
        );
        assert_eq!(
            permission_mode_from_agent("yolo"),
            Some(PermissionMode::FullAccess)
        );
        assert_eq!(permission_mode_from_agent("plan"), None);

        let (_, line) = INSTANCE
            .set_permission_mode_line(Some("sid-1"), Some("mode"), PermissionMode::Auto)
            .unwrap();
        assert!(line.contains("\"session/set_config_option\""));
        assert!(line.contains("\"configId\":\"mode\""));
        assert!(line.contains("\"value\":\"auto\""));
        let (_, full) = INSTANCE
            .set_permission_mode_line(Some("sid-1"), None, PermissionMode::FullAccess)
            .unwrap();
        assert!(full.contains("\"session/set_mode\""));
        assert!(full.contains("\"modeId\":\"yolo\""));
        assert!(INSTANCE.defers_permission_mode_until_session());
    }

    #[test]
    fn effort_uses_thinking_level_config_option() {
        let line = INSTANCE
            .set_reasoning_effort_line(Some("sid-1"), None, "high")
            .unwrap();
        assert!(line.contains("\"session/set_config_option\""));
        assert!(line.contains("\"thinking_level\""));
        assert!(line.contains("\"high\""));
        let custom = INSTANCE
            .set_reasoning_effort_line(Some("sid-1"), Some("effortLevel"), "low")
            .unwrap();
        assert!(custom.contains("\"configId\":\"effortLevel\""));
    }
}
