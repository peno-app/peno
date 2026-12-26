//! OpenCode provider: launches `opencode acp` and speaks ACP over stdio.

pub mod history;
pub mod quota;
pub mod tools;

use std::path::Path;

use serde_json::Value;

use super::acp::{AcpAdapter, AcpFlavor, protocol};
use super::events::{InputAttachment, ModelInfo, PermissionMode};
use super::provider::{
    LoadedHistory, PermissionAnswer, Provider, ProviderKind, QuestionAnswer, SessionAdapter,
    TitleInvocation,
};

pub static INSTANCE: OpenCodeProvider = OpenCodeProvider;

pub struct OpenCodeProvider;

/// ACP server over stdio; login reuses `opencode auth login`.
pub const BASE_ARGS: &[&str] = &["acp"];

/// OpenCode has no native mode for skipping approvals (its `mode` config option
/// selects primary agents like `build`/`plan`, not permission levels), so Ask
/// follows agent requests and Full access is host-enforced by auto-answering.
const PERMISSION_MODES: &[PermissionMode] = &[PermissionMode::Ask, PermissionMode::FullAccess];

/// Executable: `opencode` from PATH by default; tests override with
/// `NSH_OPENCODE_BIN`.
pub fn program() -> String {
    std::env::var("NSH_OPENCODE_BIN")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "opencode".to_owned())
}

pub fn launch_args() -> Vec<String> {
    BASE_ARGS.iter().map(|arg| (*arg).to_owned()).collect()
}

/// Extract the last step's answer from `opencode run --format json` events.
pub fn parse_title_output(output: &str) -> String {
    let mut text = String::new();
    let mut saw_event = false;
    for line in output.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            return output.trim().to_owned();
        };
        saw_event = true;
        match value.get("type").and_then(Value::as_str) {
            Some("text") => {
                if let Some(part) = value.pointer("/part/text").and_then(Value::as_str) {
                    text.push_str(part);
                }
            }
            Some("step_start") => text.clear(),
            _ => {}
        }
    }
    if saw_event {
        text.trim().to_owned()
    } else {
        output.trim().to_owned()
    }
}

impl Provider for OpenCodeProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::OpenCode
    }

    fn program(&self) -> String {
        program()
    }

    fn launch_env(&self) -> Vec<(String, String)> {
        // 1.x cannot answer the question tool over ACP; 2.x negotiates form
        // elicitation from client capabilities instead of this guard.
        vec![
            ("OPENCODE_CLIENT".to_owned(), "acp".to_owned()),
            (
                "OPENCODE_ENABLE_QUESTION_TOOL".to_owned(),
                "false".to_owned(),
            ),
        ]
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
        Box::new(AcpAdapter::for_resume(AcpFlavor::OpenCode, resume))
    }

    fn initial_lines(
        &self,
        cwd: &Path,
        resume: Option<&str>,
        _model: Option<&ModelInfo>,
        _permission_mode: PermissionMode,
    ) -> Vec<String> {
        let _ = (cwd, resume);
        vec![protocol::initialize_line_with_elicitation()]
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

    fn set_model_line(&self, session_id: Option<&str>, model: &ModelInfo) -> Option<String> {
        Some(protocol::set_config_option_line(
            session_id?,
            "model",
            &model.id,
        ))
    }

    fn set_reasoning_effort_line(
        &self,
        session_id: Option<&str>,
        config_id: Option<&str>,
        effort: &str,
    ) -> Option<String> {
        Some(protocol::set_config_option_line(
            session_id?,
            config_id.unwrap_or("effort"),
            effort,
        ))
    }

    fn title_invocation(
        &self,
        system: &str,
        user: &str,
        model: Option<&ModelInfo>,
        _output_file: &str,
    ) -> Option<TitleInvocation> {
        let mut args = vec![
            "run".to_owned(),
            "--agent".to_owned(),
            "build".to_owned(),
            "--format".to_owned(),
            "json".to_owned(),
        ];
        if let Some(model) = model
            && !model.id.trim().is_empty()
        {
            args.push("--model".to_owned());
            args.push(model.id.clone());
        }
        Some(TitleInvocation {
            args,
            stdin: Some(format!("{system}\n\n{user}")),
            read_output_file: false,
        })
    }

    fn parse_title_output(&self, output: &str) -> String {
        parse_title_output(output)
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

    fn dispose_session_line(&self, session_id: &str) -> Option<String> {
        Some(protocol::session_delete_line(session_id))
    }

    fn disposes_probe_sessions(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_args_use_opencode_acp_with_client_env() {
        assert_eq!(launch_args(), vec!["acp"]);
        assert_eq!(
            INSTANCE.launch_env(),
            vec![
                ("OPENCODE_CLIENT".to_owned(), "acp".to_owned()),
                (
                    "OPENCODE_ENABLE_QUESTION_TOOL".to_owned(),
                    "false".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn handshake_advertises_elicitation_form_and_answers_questions() {
        let initial = INSTANCE.initial_lines(Path::new("/tmp"), None, None, PermissionMode::Ask);
        let value: Value = serde_json::from_str(&initial[0]).unwrap();
        assert_eq!(
            value["params"]["clientCapabilities"]["elicitation"]["form"],
            serde_json::json!({})
        );
        let raw_id = serde_json::json!("elic-oc");
        let input = serde_json::json!({});
        let answers = [("q0".to_owned(), serde_json::json!("vue"))];
        let line = INSTANCE
            .question_line(&QuestionAnswer {
                request_id: "elic-oc",
                raw_id: Some(&raw_id),
                input: &input,
                answers: Some(&answers),
                session_id: None,
                tool_use_id: None,
                via_permission: false,
            })
            .unwrap();
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["id"], "elic-oc");
        assert_eq!(value["result"]["action"], "accept");
        assert_eq!(value["result"]["content"]["q0"], "vue");
        let declined = INSTANCE
            .question_line(&QuestionAnswer {
                request_id: "elic-oc",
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
    fn permission_modes_are_ask_and_host_enforced_full_access() {
        assert_eq!(
            PERMISSION_MODES,
            &[PermissionMode::Ask, PermissionMode::FullAccess]
        );
        assert!(
            INSTANCE
                .set_permission_mode_line(Some("s1"), None, PermissionMode::FullAccess)
                .is_none()
        );
    }

    #[test]
    fn model_and_effort_use_config_options() {
        let model = ModelInfo::from_observed("fake/model-two");
        let line = INSTANCE.set_model_line(Some("s1"), &model).unwrap();
        assert!(line.contains("\"session/set_config_option\""), "{line}");
        assert!(line.contains("\"configId\":\"model\""), "{line}");
        assert!(line.contains("\"value\":\"fake/model-two\""), "{line}");
        let line = INSTANCE
            .set_reasoning_effort_line(Some("s1"), None, "high")
            .unwrap();
        assert!(line.contains("\"configId\":\"effort\""), "{line}");
        assert!(line.contains("\"value\":\"high\""), "{line}");
    }

    #[test]
    fn dispose_line_deletes_probe_sessions() {
        let line = INSTANCE.dispose_session_line("ses_1").unwrap();
        assert!(line.contains("\"method\":\"session/delete\""), "{line}");
        assert!(line.contains("\"sessionId\":\"ses_1\""), "{line}");
    }

    #[test]
    fn title_output_reads_json_events_and_resets_per_step() {
        let output = [
            r#"{"type":"step_start","part":{}}"#,
            r#"{"type":"text","part":{"text":"First"}}"#,
            r#"{"type":"step_start","part":{}}"#,
            r#"{"type":"text","part":{"text":"Refined title"}}"#,
        ]
        .join("\n");
        assert_eq!(parse_title_output(&output), "Refined title");
        assert_eq!(parse_title_output("  plain title  "), "plain title");
        let invocation = INSTANCE
            .title_invocation(
                "system",
                "user",
                Some(&ModelInfo::from_observed("fake/model-two")),
                "/tmp/out",
            )
            .unwrap();
        assert_eq!(invocation.args[0], "run");
        assert!(
            invocation
                .args
                .windows(2)
                .any(|pair| pair == ["--format", "json"])
        );
        assert!(
            invocation
                .args
                .windows(2)
                .any(|pair| pair == ["--model", "fake/model-two"])
        );
        assert!(invocation.stdin.as_deref().unwrap().contains("user"));
        assert!(!invocation.read_output_file);
    }
}
