//! CodeBuddy provider: launches `codebuddy --acp` and speaks ACP over stdio.

pub mod history;
pub mod quota;

use std::path::Path;

use serde_json::{Value, json};

use super::acp::{AcpAdapter, AcpFlavor, protocol};
use super::events::{InputAttachment, ModelInfo, PermissionMode};
use super::provider::{
    LoadedHistory, PermissionAnswer, Provider, ProviderKind, QuestionAnswer, SessionAdapter,
    SteerMode, TitleInvocation,
};

pub static INSTANCE: CodeBuddyProvider = CodeBuddyProvider;

pub struct CodeBuddyProvider;

/// ACP server; starts in the default (ask) mode and switches permission mode
/// through session config options after the session id is known.
pub const BASE_ARGS: &[&str] = &["--acp", "--permission-mode", "default"];

const PERMISSION_MODES: &[PermissionMode] = &[
    PermissionMode::Ask,
    PermissionMode::AcceptEdits,
    PermissionMode::Auto,
    PermissionMode::FullAccess,
];

/// Raw ACP mode ids advertised by CodeBuddy, mapped to neutral modes.
/// Bypass Permissions is intentionally not Full access: it still asks before
/// risky commands, while Full Access skips all permission checks.
pub(crate) fn permission_mode_from_agent(value: &str) -> Option<PermissionMode> {
    match value {
        "default" => Some(PermissionMode::Ask),
        "acceptEdits" => Some(PermissionMode::AcceptEdits),
        "auto" => Some(PermissionMode::Auto),
        "fullAccess" => Some(PermissionMode::FullAccess),
        _ => None,
    }
}

pub(crate) fn permission_mode_to_agent(mode: PermissionMode) -> Option<&'static str> {
    match mode {
        PermissionMode::Ask => Some("default"),
        PermissionMode::AcceptEdits => Some("acceptEdits"),
        PermissionMode::Auto => Some("auto"),
        PermissionMode::FullAccess => Some("fullAccess"),
    }
}

/// Executable: `codebuddy` from PATH by default; tests override with `NSH_CODEBUDDY_BIN`.
pub fn program() -> String {
    crate::env_overrides::var("NSH_CODEBUDDY_BIN")
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "codebuddy".to_owned())
}

pub fn launch_args() -> Vec<String> {
    BASE_ARGS.iter().map(|arg| (*arg).to_owned()).collect()
}

impl Provider for CodeBuddyProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::CodeBuddy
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
            AcpAdapter::for_resume(AcpFlavor::CodeBuddy, resume)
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
            "_meta": { "codebuddy.ai": { "question": true } }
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
        Some(protocol::codebuddy_question_response_line(
            raw_id,
            answer.answers,
        ))
    }

    fn question_lines(&self, answer: &QuestionAnswer<'_>) -> Vec<String> {
        if !answer.via_permission {
            return self.question_line(answer).into_iter().collect();
        }
        let Some(raw_id) = answer.raw_id else {
            return Vec::new();
        };
        let accepted = answer.answers.is_some();
        let mut lines = vec![protocol::permission_response_line(
            raw_id,
            Some(if accepted { "allow" } else { "reject" }),
        )];
        if accepted
            && let (Some(session_id), Some(tool_call_id)) = (answer.session_id, answer.tool_use_id)
        {
            lines.push(protocol::codebuddy_resolve_interruption_line(
                session_id,
                tool_call_id,
                answer.answers,
            ));
        }
        lines
    }

    fn interrupt_line(&self, session_id: Option<&str>, _turn_id: Option<&str>) -> Option<String> {
        Some(protocol::cancel_line(session_id?))
    }

    fn steer_mode(&self) -> SteerMode {
        SteerMode::Acknowledged
    }

    fn steer_line_with_attachments(
        &self,
        text: &str,
        attachments: &[InputAttachment],
        session_id: Option<&str>,
        _turn_id: Option<&str>,
        _model: Option<&ModelInfo>,
        _effort: Option<&str>,
    ) -> Option<String> {
        Some(protocol::codebuddy_steer_line(
            session_id?,
            text,
            attachments,
        ))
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
            config_id.unwrap_or("thought_level"),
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
            "--tools".to_owned(),
            String::new(),
        ];
        if let Some(model) = model {
            args.push("--model".to_owned());
            args.push(model.id.clone());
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
    fn launch_args_use_acp_and_default_permission_mode() {
        assert_eq!(launch_args(), vec!["--acp", "--permission-mode", "default"]);
    }

    #[test]
    fn handshake_advertises_question_capability_and_answers_questions() {
        let initial = INSTANCE.initial_lines(Path::new("/tmp"), None, None, PermissionMode::Ask);
        let value: Value = serde_json::from_str(&initial[0]).unwrap();
        assert_eq!(
            value["params"]["clientCapabilities"]["_meta"]["codebuddy.ai"]["question"],
            json!(true)
        );
        let raw_id = json!("cbq-1");
        let answers = [
            ("q_0".to_owned(), json!("React")),
            ("q_1".to_owned(), json!(["TypeScript", "Rust"])),
        ];
        let line = INSTANCE
            .question_line(&QuestionAnswer {
                request_id: "cbq-1",
                raw_id: Some(&raw_id),
                input: &json!({}),
                answers: Some(&answers),
                session_id: Some("sid-1"),
                tool_use_id: Some("call-1"),
                via_permission: false,
            })
            .unwrap();
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["id"], "cbq-1");
        assert_eq!(value["result"]["outcome"]["outcome"], "submitted");
        assert_eq!(
            value["result"]["outcome"]["data"]["answers"]["q_0"],
            "React"
        );
        assert_eq!(
            value["result"]["outcome"]["data"]["answers"]["q_1"],
            json!(["TypeScript", "Rust"])
        );
        let declined = INSTANCE
            .question_line(&QuestionAnswer {
                request_id: "cbq-1",
                raw_id: Some(&raw_id),
                input: &json!({}),
                answers: None,
                session_id: Some("sid-1"),
                tool_use_id: Some("call-1"),
                via_permission: false,
            })
            .unwrap();
        let value: Value = serde_json::from_str(&declined).unwrap();
        assert_eq!(value["result"]["outcome"]["outcome"], "cancelled");

        let permission_id = json!(0);
        let lines = INSTANCE.question_lines(&QuestionAnswer {
            request_id: "0",
            raw_id: Some(&permission_id),
            input: &json!({}),
            answers: Some(&answers),
            session_id: Some("sid-1"),
            tool_use_id: Some("call-1"),
            via_permission: true,
        });
        assert_eq!(lines.len(), 2);
        let permission: Value = serde_json::from_str(&lines[0]).unwrap();
        assert_eq!(permission["id"], 0);
        assert_eq!(permission["result"]["outcome"]["optionId"], "allow");
        let resolve: Value = serde_json::from_str(&lines[1]).unwrap();
        assert_eq!(resolve["method"], "_codebuddy.ai/resolveInterruption");
        assert_eq!(resolve["params"]["sessionId"], "sid-1");
        assert_eq!(resolve["params"]["toolCallId"], "call-1");
        assert_eq!(resolve["params"]["decision"], "allow");
        assert_eq!(
            resolve["params"]["answers"]["q_1"],
            json!(["TypeScript", "Rust"])
        );

        let rejected = INSTANCE.question_lines(&QuestionAnswer {
            request_id: "0",
            raw_id: Some(&permission_id),
            input: &json!({}),
            answers: None,
            session_id: Some("sid-1"),
            tool_use_id: Some("call-1"),
            via_permission: true,
        });
        assert_eq!(rejected.len(), 1);
        let permission: Value = serde_json::from_str(&rejected[0]).unwrap();
        assert_eq!(permission["result"]["outcome"]["optionId"], "reject");
    }

    #[test]
    fn handshake_splits_initialize_from_session_open() {
        let cwd = Path::new("/tmp/project");
        let initial = INSTANCE.initial_lines(cwd, None, None, PermissionMode::Ask);
        assert_eq!(initial.len(), 1);
        assert!(initial[0].contains("\"method\":\"initialize\""));
        let fresh = INSTANCE.session_open_line(cwd, None).unwrap();
        assert!(fresh.contains("\"method\":\"session/new\""));
        let resumed = INSTANCE.session_open_line(cwd, Some("cb-1")).unwrap();
        assert!(resumed.contains("\"session/load\"") && resumed.contains("cb-1"));
    }

    #[test]
    fn permission_modes_map_to_codebuddy_native_values() {
        assert_eq!(
            permission_mode_from_agent("fullAccess"),
            Some(PermissionMode::FullAccess)
        );
        assert_eq!(permission_mode_from_agent("bypassPermissions"), None);
        assert_eq!(permission_mode_from_agent("plan"), None);
        let (_, line) = INSTANCE
            .set_permission_mode_line(Some("cb-1"), Some("mode"), PermissionMode::FullAccess)
            .unwrap();
        assert!(line.contains("\"session/set_config_option\""), "{line}");
        assert!(line.contains("\"configId\":\"mode\""), "{line}");
        assert!(line.contains("\"value\":\"fullAccess\""), "{line}");
        assert!(!line.contains("bypassPermissions"), "{line}");
        let (_, fallback) = INSTANCE
            .set_permission_mode_line(Some("cb-1"), None, PermissionMode::Auto)
            .unwrap();
        assert!(fallback.contains("\"session/set_mode\""), "{fallback}");
        assert!(fallback.contains("\"modeId\":\"auto\""), "{fallback}");
    }

    #[test]
    fn effort_uses_thought_level_config_option() {
        let line = INSTANCE
            .set_reasoning_effort_line(Some("cb-1"), None, "high")
            .unwrap();
        assert!(line.contains("\"session/set_config_option\""));
        assert!(line.contains("\"thought_level\""));
        assert!(line.contains("\"high\""));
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
