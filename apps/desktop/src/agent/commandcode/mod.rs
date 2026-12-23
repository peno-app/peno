//! Command Code provider: launches `command-code acp` and speaks ACP over stdio.

pub mod history;

use std::path::Path;

use serde_json::Value;

use super::acp::{AcpAdapter, AcpFlavor, protocol};
use super::events::{
    AttachmentKind, InputAttachment, ModelInfo, PermissionMode,
};
use super::provider::{
    base64_encode, prompt_with_attachment_paths, LoadedHistory, PermissionAnswer, Provider,
    ProviderKind, SessionAdapter, TitleInvocation,
};

pub static INSTANCE: CommandCodeProvider = CommandCodeProvider;

pub struct CommandCodeProvider;

/// ACP server over stdio; login reuses `command-code login`.
pub const BASE_ARGS: &[&str] = &["acp"];

/// Command Code has no classifier "auto" mode: its raw `plan` and `dont-ask`
/// ids stay unoffered like Qoder's `dontAsk`.
const PERMISSION_MODES: &[PermissionMode] = &[
    PermissionMode::Ask,
    PermissionMode::AcceptEdits,
    PermissionMode::FullAccess,
];

/// Raw ACP mode ids advertised by Command Code, mapped to neutral modes.
pub(crate) fn permission_mode_from_agent(value: &str) -> Option<PermissionMode> {
    match value {
        "default" => Some(PermissionMode::Ask),
        "auto-accept" | "accept-edits" | "acceptEdits" => Some(PermissionMode::AcceptEdits),
        "bypass" | "bypassPermissions" => Some(PermissionMode::FullAccess),
        _ => None,
    }
}

pub(crate) fn permission_mode_to_agent(mode: PermissionMode) -> Option<&'static str> {
    match mode {
        PermissionMode::Ask => Some("default"),
        PermissionMode::AcceptEdits => Some("auto-accept"),
        PermissionMode::FullAccess => Some("bypass"),
        PermissionMode::Auto => None,
    }
}

/// Executable: `command-code` from PATH by default; tests override with
/// `NSH_COMMAND_CODE_BIN`. Avoid the `cmd` alias (collides with cmd.exe).
pub fn program() -> String {
    std::env::var("NSH_COMMAND_CODE_BIN")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "command-code".to_owned())
}

pub fn launch_args() -> Vec<String> {
    BASE_ARGS.iter().map(|arg| (*arg).to_owned()).collect()
}

impl Provider for CommandCodeProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::CommandCode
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
            AcpAdapter::for_resume(AcpFlavor::CommandCode, resume)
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
        vec![protocol::initialize_line()]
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
        let images: Vec<(String, String)> = attachments
            .iter()
            .filter(|attachment| {
                attachment.kind == AttachmentKind::Image && attachment.data.is_some()
            })
            .filter_map(|attachment| {
                attachment
                    .data
                    .as_ref()
                    .map(|data| (attachment.mime.clone(), base64_encode(data)))
            })
            .collect();
        if images.is_empty() {
            let prompt = prompt_with_attachment_paths(text, attachments);
            return Some(protocol::prompt_line(session_id?, &prompt));
        }
        let path_only: Vec<InputAttachment> = attachments
            .iter()
            .filter(|attachment| {
                attachment.kind != AttachmentKind::Image || attachment.data.is_none()
            })
            .cloned()
            .collect();
        let prompt = prompt_with_attachment_paths(text, &path_only);
        Some(protocol::prompt_line_with_images(
            session_id?,
            &prompt,
            &images,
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
        let option_id = protocol::select_option(answer.options, answer.allow, answer.always);
        Some(protocol::permission_response_line(
            raw_id,
            option_id.as_deref(),
        ))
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
            config_id.unwrap_or("effort"),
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
        _system: &str,
        _user: &str,
        _model: Option<&ModelInfo>,
        _output_file: &str,
    ) -> Option<TitleInvocation> {
        None
    }

    fn list_sessions(&self, cwd: &Path) -> Vec<String> {
        history::list_sessions(cwd)
    }

    fn load_history(&self, cwd: &Path, session_id: &str) -> Option<LoadedHistory> {
        history::load_session_history(cwd, session_id)
    }

    fn session_usage(&self, cwd: &Path, session_id: &str) -> Option<crate::agent::provider::HistoryUsage> {
        history::load_session_usage(cwd, session_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_args_use_command_code_acp() {
        assert_eq!(launch_args(), vec!["acp"]);
    }

    #[test]
    fn permission_modes_map_to_command_code_native_values() {
        assert_eq!(permission_mode_from_agent("default"), Some(PermissionMode::Ask));
        assert_eq!(
            permission_mode_from_agent("auto-accept"),
            Some(PermissionMode::AcceptEdits)
        );
        assert_eq!(
            permission_mode_from_agent("bypass"),
            Some(PermissionMode::FullAccess)
        );
        assert_eq!(permission_mode_from_agent("plan"), None);
        assert_eq!(permission_mode_from_agent("dont-ask"), None);
        assert_eq!(permission_mode_from_agent("auto"), None);
        assert_eq!(permission_mode_to_agent(PermissionMode::Auto), None);
        let (_, line) = INSTANCE
            .set_permission_mode_line(Some("cc-1"), None, PermissionMode::AcceptEdits)
            .unwrap();
        assert!(line.contains("\"method\":\"session/set_mode\""), "{line}");
        assert!(line.contains("\"modeId\":\"auto-accept\""), "{line}");
        let (_, line) = INSTANCE
            .set_permission_mode_line(Some("cc-1"), None, PermissionMode::FullAccess)
            .unwrap();
        assert!(line.contains("\"modeId\":\"bypass\""), "{line}");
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
        let resumed = INSTANCE.session_open_line(cwd, Some("cc-1")).unwrap();
        assert!(resumed.contains("\"session/load\"") && resumed.contains("cc-1"));
    }

    #[test]
    fn effort_uses_effort_config_option() {
        let line = INSTANCE
            .set_reasoning_effort_line(Some("cc-1"), None, "high")
            .unwrap();
        assert!(line.contains("\"session/set_config_option\""), "{line}");
        assert!(line.contains("\"configId\":\"effort\""), "{line}");
        assert!(line.contains("\"value\":\"high\""), "{line}");
        let line = INSTANCE
            .set_reasoning_effort_line(Some("cc-1"), Some("effort"), "low")
            .unwrap();
        assert!(line.contains("\"configId\":\"effort\""), "{line}");
    }
}
