//! Claude Code provider: launches the `claude` CLI and speaks its stream-json
//! protocol (see `docs/claude-stream-json.md`).

pub mod adapter;
pub mod history;
pub mod protocol;
pub mod quota;

use std::path::Path;

use serde_json::Value;

use super::events::{
    AttachmentKind, EffortOption, EffortState, InputAttachment, ModelInfo, PermissionMode,
};
use super::provider::{
    LoadedHistory, PermissionAnswer, Provider, ProviderKind, QuestionAnswer, SessionAdapter,
    SteerMode, TitleInvocation,
};
use adapter::ClaudeAdapter;

/// The single Claude Code provider instance.
pub static INSTANCE: ClaudeProvider = ClaudeProvider;

/// ClaudeProvider: the `Provider` implementation for Claude Code.
pub struct ClaudeProvider;

/// Launch arguments (verified, see `docs/claude-stream-json.md`).
pub const BASE_ARGS: &[&str] = &[
    "--print",
    "--verbose",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--include-partial-messages",
    "--permission-prompt-tool",
    "stdio",
];

/// Executable: `claude` from PATH by default; tests override it with `NSH_CLAUDE_BIN`.
pub fn program() -> String {
    crate::env_overrides::var("NSH_CLAUDE_BIN")
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "claude".to_owned())
}

/// Map a provider-neutral mode to Claude Code's `--permission-mode` id.
fn permission_mode_to_agent(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Ask => "default",
        PermissionMode::AcceptEdits => "acceptEdits",
        PermissionMode::Auto => "auto",
        PermissionMode::FullAccess => "bypassPermissions",
    }
}

/// Map a Claude Code permission mode id back to the provider-neutral mode.
pub(crate) fn permission_mode_from_agent(value: &str) -> Option<PermissionMode> {
    match value {
        "default" | "manual" => Some(PermissionMode::Ask),
        "acceptEdits" => Some(PermissionMode::AcceptEdits),
        "auto" => Some(PermissionMode::Auto),
        "bypassPermissions" => Some(PermissionMode::FullAccess),
        _ => None,
    }
}

/// Launch arguments, with `--resume <session-id>` when resuming,
/// `--effort <level>` when a reasoning effort was chosen, and the permission
/// mode flag.
pub fn launch_args(
    resume: Option<&str>,
    effort: Option<&str>,
    permission_mode: PermissionMode,
) -> Vec<String> {
    let mut args: Vec<String> = BASE_ARGS.iter().map(|s| (*s).to_owned()).collect();
    args.push("--permission-mode".to_owned());
    args.push(permission_mode_to_agent(permission_mode).to_owned());
    if let Some(id) = resume {
        args.push("--resume".to_owned());
        args.push(id.to_owned());
    }
    if let Some(level) = effort.filter(|level| !level.is_empty()) {
        args.push("--effort".to_owned());
        args.push(level.to_owned());
    }
    args
}

const PERMISSION_MODES: &[PermissionMode] = &[
    PermissionMode::Ask,
    PermissionMode::AcceptEdits,
    PermissionMode::Auto,
    PermissionMode::FullAccess,
];

fn encode(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

fn claude_message(text: &str, attachments: &[InputAttachment], priority: Option<&str>) -> Value {
    let images: Vec<(String, String)> = attachments
        .iter()
        .filter(|attachment| attachment.kind == AttachmentKind::Image && attachment.data.is_some())
        .filter_map(|attachment| {
            attachment.data.as_ref().map(|data| {
                (
                    attachment.mime.clone(),
                    super::provider::base64_encode(data),
                )
            })
        })
        .collect();
    let path_only: Vec<InputAttachment> = attachments
        .iter()
        .filter(|attachment| attachment.kind != AttachmentKind::Image || attachment.data.is_none())
        .cloned()
        .collect();
    let prompt = super::provider::prompt_with_attachment_paths(text, &path_only);
    match priority {
        Some(priority) => protocol::user_message_with_priority(&prompt, &images, priority),
        None if images.is_empty() => protocol::user_message(&prompt),
        None => protocol::user_message_with_images(&prompt, &images),
    }
}

impl Provider for ClaudeProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Claude
    }

    fn program(&self) -> String {
        program()
    }

    fn launch_args(
        &self,
        resume: Option<&str>,
        effort: Option<&str>,
        permission_mode: PermissionMode,
    ) -> Vec<String> {
        launch_args(resume, effort, permission_mode)
    }

    fn permission_modes(&self) -> &'static [PermissionMode] {
        PERMISSION_MODES
    }

    fn permission_mode_from_agent_id(&self, id: &str) -> Option<PermissionMode> {
        permission_mode_from_agent(id)
    }

    fn switches_permission_mode_live(&self) -> bool {
        true
    }

    fn set_permission_mode_line(
        &self,
        _session_id: Option<&str>,
        _config_id: Option<&str>,
        mode: PermissionMode,
    ) -> Option<(String, String)> {
        // Claude refuses `bypassPermissions` on a session it did not launch
        // with; Full access is host-enforced until the next spawn resumes
        // with the flag.
        if mode == PermissionMode::FullAccess {
            return None;
        }
        let request_id = format!(
            "{}{}",
            protocol::SET_PERMISSION_MODE_ID_PREFIX,
            protocol::new_request_id()
        );
        let line = encode(&protocol::set_permission_mode_request(
            &request_id,
            permission_mode_to_agent(mode),
        ));
        Some((request_id, line))
    }

    fn adapter(&self, _resume: Option<&str>) -> Box<dyn SessionAdapter> {
        Box::new(ClaudeAdapter::new())
    }

    fn user_message_line(
        &self,
        text: &str,
        _session_id: Option<&str>,
        _model: Option<&ModelInfo>,
        _effort: Option<&str>,
    ) -> Option<String> {
        Some(encode(&protocol::user_message(text)))
    }

    fn user_message_line_with_attachments(
        &self,
        text: &str,
        attachments: &[InputAttachment],
        _session_id: Option<&str>,
        _model: Option<&ModelInfo>,
        _effort: Option<&str>,
    ) -> Option<String> {
        Some(encode(&claude_message(text, attachments, None)))
    }

    fn steer_mode(&self) -> SteerMode {
        SteerMode::FireAndForget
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
        Some(encode(&claude_message(text, attachments, Some("now"))))
    }

    fn permission_line(&self, answer: &PermissionAnswer<'_>) -> Option<String> {
        if answer.allow {
            if answer.always && !answer.permission_suggestions.is_empty() {
                return Some(encode(&protocol::allow_response_with_permissions(
                    answer.request_id,
                    answer.input,
                    answer.permission_suggestions,
                )));
            }
            self.allow_line(answer.request_id, answer.raw_id, answer.input)
        } else {
            self.deny_line(answer.request_id, answer.raw_id, answer.message)
        }
    }

    fn allow_line(
        &self,
        request_id: &str,
        _raw_id: Option<&Value>,
        input: &Value,
    ) -> Option<String> {
        Some(encode(&protocol::allow_response(request_id, input)))
    }

    fn deny_line(
        &self,
        request_id: &str,
        _raw_id: Option<&Value>,
        message: &str,
    ) -> Option<String> {
        Some(encode(&protocol::deny_response(request_id, message)))
    }

    fn question_line(&self, answer: &QuestionAnswer<'_>) -> Option<String> {
        let Some(entries) = answer.answers else {
            return Some(encode(&protocol::deny_response(
                answer.request_id,
                "User declined to answer questions.",
            )));
        };
        let mut mapped = serde_json::Map::new();
        for (key, value) in entries {
            let text = match value {
                Value::String(text) => text.trim().to_owned(),
                Value::Array(items) => items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|item| !item.is_empty())
                    .collect::<Vec<_>>()
                    .join(", "),
                _ => String::new(),
            };
            if !text.is_empty() {
                mapped.insert(key.clone(), Value::String(text));
            }
        }
        if mapped.is_empty() {
            return Some(encode(&protocol::deny_response(
                answer.request_id,
                "User declined to answer questions.",
            )));
        }
        let mut updated = match answer.input {
            Value::Object(map) => map.clone(),
            _ => serde_json::Map::new(),
        };
        updated.insert("answers".to_owned(), Value::Object(mapped));
        Some(encode(&protocol::allow_response(
            answer.request_id,
            &Value::Object(updated),
        )))
    }

    fn interrupt_line(&self, _session_id: Option<&str>, _turn_id: Option<&str>) -> Option<String> {
        Some(encode(&protocol::interrupt_request(
            &protocol::new_request_id(),
        )))
    }

    fn models_request_line(&self) -> String {
        encode(&protocol::list_models_request(&protocol::new_request_id()))
    }

    fn set_model_line(&self, _session_id: Option<&str>, model: &ModelInfo) -> Option<String> {
        Some(encode(&protocol::set_model_request(
            &format!(
                "{}{}",
                protocol::SET_MODEL_ID_PREFIX,
                protocol::new_request_id()
            ),
            &model.id,
        )))
    }

    fn model_launch_args(&self, model: &ModelInfo) -> Vec<String> {
        if model.id.is_empty() {
            return Vec::new();
        }
        vec!["--model".to_owned(), model.id.clone()]
    }

    fn reports_model_switch(&self) -> bool {
        true
    }

    fn turn_usage_is_cumulative(&self) -> bool {
        true
    }

    fn default_effort_state(&self) -> EffortState {
        let level = |id: &str| EffortOption {
            id: id.to_owned(),
            label: id.to_owned(),
        };
        EffortState {
            options: vec![
                level("low"),
                level("medium"),
                level("high"),
                level("xhigh"),
                level("max"),
            ],
            selected: None,
            allow_default: true,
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
            "--output-format".to_owned(),
            "text".to_owned(),
            "--no-session-persistence".to_owned(),
            "--system-prompt".to_owned(),
            system.to_owned(),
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
    fn question_line_merges_answers_into_updated_input() {
        let input = serde_json::json!({
            "questions": [{
                "question": "Which framework?",
                "header": "Framework",
                "options": [{"label": "React"}, {"label": "Vue"}],
                "multiSelect": false
            }]
        });
        let answers = [
            ("Which framework?".to_owned(), serde_json::json!("Vue")),
            (
                "Which languages?".to_owned(),
                serde_json::json!(["TypeScript", "Rust"]),
            ),
        ];
        let line = INSTANCE
            .question_line(&QuestionAnswer {
                request_id: "req-q",
                raw_id: None,
                input: &input,
                answers: Some(&answers),
                session_id: None,
                tool_use_id: Some("toolu-q"),
                via_permission: false,
            })
            .unwrap();
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["type"], "control_response");
        assert_eq!(value["response"]["request_id"], "req-q");
        assert_eq!(value["response"]["response"]["behavior"], "allow");
        assert_eq!(
            value["response"]["response"]["updatedInput"]["questions"][0]["question"],
            "Which framework?"
        );
        assert_eq!(
            value["response"]["response"]["updatedInput"]["answers"]["Which framework?"],
            "Vue"
        );
        assert_eq!(
            value["response"]["response"]["updatedInput"]["answers"]["Which languages?"],
            "TypeScript, Rust"
        );
        let declined = INSTANCE
            .question_line(&QuestionAnswer {
                request_id: "req-q",
                raw_id: None,
                input: &input,
                answers: None,
                session_id: None,
                tool_use_id: Some("toolu-q"),
                via_permission: false,
            })
            .unwrap();
        let value: Value = serde_json::from_str(&declined).unwrap();
        assert_eq!(value["response"]["response"]["behavior"], "deny");
    }

    #[test]
    fn permission_modes_and_launch_args_cover_all_four_modes() {
        assert_eq!(
            PERMISSION_MODES,
            &[
                PermissionMode::Ask,
                PermissionMode::AcceptEdits,
                PermissionMode::Auto,
                PermissionMode::FullAccess,
            ]
        );
        for (mode, expected) in [
            (PermissionMode::Ask, "default"),
            (PermissionMode::AcceptEdits, "acceptEdits"),
            (PermissionMode::Auto, "auto"),
            (PermissionMode::FullAccess, "bypassPermissions"),
        ] {
            let args = launch_args(None, None, mode);
            let flag = args
                .iter()
                .position(|arg| arg == "--permission-mode")
                .unwrap();
            assert_eq!(args[flag + 1], expected, "{mode:?}");
        }
    }

    #[test]
    fn launch_args_include_required_flags_and_optional_resume() {
        let args = launch_args(None, None, PermissionMode::Ask);
        for flag in [
            "--print",
            "--input-format",
            "stream-json",
            "--output-format",
            "--include-partial-messages",
            "--permission-prompt-tool",
            "stdio",
        ] {
            assert!(args.contains(&flag.to_owned()), "missing {flag}");
        }
        let mode = args.iter().position(|a| a == "--permission-mode").unwrap();
        assert_eq!(args[mode + 1], "default");
        assert!(!args.contains(&"--resume".to_owned()));

        let resumed = launch_args(Some("abc-123"), Some("high"), PermissionMode::FullAccess);
        let pos = resumed.iter().position(|a| a == "--resume").unwrap();
        assert_eq!(resumed[pos + 1], "abc-123");
        let effort = resumed.iter().position(|a| a == "--effort").unwrap();
        assert_eq!(resumed[effort + 1], "high");
        let mode = resumed
            .iter()
            .position(|a| a == "--permission-mode")
            .unwrap();
        assert_eq!(resumed[mode + 1], "bypassPermissions");
    }
}

#[cfg(test)]
mod title_tests {
    use super::*;

    #[test]
    fn title_invocation_is_tool_free_and_ephemeral() {
        let model = ModelInfo::from_observed("haiku");
        let invocation = INSTANCE
            .title_invocation("system prompt", "user prompt", Some(&model), "/tmp/out")
            .expect("claude title invocation");
        assert!(invocation.args.contains(&"--print".to_owned()));
        assert!(
            invocation
                .args
                .contains(&"--no-session-persistence".to_owned())
        );
        assert!(invocation.args.contains(&"--system-prompt".to_owned()));
        assert!(invocation.args.contains(&"--tools".to_owned()));
        assert!(
            invocation
                .args
                .windows(2)
                .any(|w| w == ["--model", "haiku"])
        );
        assert!(invocation.args.contains(&"user prompt".to_owned()));
        assert!(!invocation.read_output_file);
    }
}
