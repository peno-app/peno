//! fx provider: launches `fx acp` and speaks ACP over stdio.

pub mod history;
pub mod tools;

use std::path::Path;

use serde_json::Value;

use super::acp::{AcpAdapter, AcpFlavor, protocol};
use super::events::{
    AttachmentKind, InputAttachment, ModelInfo, PermissionMode,
};
use super::provider::{
    base64_encode, prompt_with_attachment_paths, LoadedHistory, PermissionAnswer, Provider,
    ProviderKind, SessionAdapter,
};

pub static INSTANCE: FxProvider = FxProvider;

pub struct FxProvider;

/// ACP server over stdio; provider credentials reuse `fx login`.
pub const BASE_ARGS: &[&str] = &["acp"];

/// fx advertises native `ask`, `auto` and `full-access` modes. There is no
/// separate accept-edits mode, so Accept entries stays out of the picker.
const PERMISSION_MODES: &[PermissionMode] = &[
    PermissionMode::Ask,
    PermissionMode::Auto,
    PermissionMode::FullAccess,
];

/// Raw ACP mode ids advertised by fx, mapped to neutral modes.
pub(crate) fn permission_mode_from_agent(value: &str) -> Option<PermissionMode> {
    match value {
        "ask" => Some(PermissionMode::Ask),
        "auto" => Some(PermissionMode::Auto),
        "full-access" | "full_access" | "yolo" => Some(PermissionMode::FullAccess),
        _ => None,
    }
}

pub(crate) fn permission_mode_to_agent(mode: PermissionMode) -> Option<&'static str> {
    match mode {
        PermissionMode::Ask => Some("ask"),
        PermissionMode::Auto => Some("auto"),
        PermissionMode::FullAccess => Some("full-access"),
        PermissionMode::AcceptEdits => None,
    }
}

/// Executable: `fx` from PATH by default; tests override with `NSH_FX_BIN`.
pub fn program() -> String {
    std::env::var("NSH_FX_BIN")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "fx".to_owned())
}

pub fn launch_args(permission_mode: PermissionMode) -> Vec<String> {
    let mut args: Vec<String> = BASE_ARGS.iter().map(|arg| (*arg).to_owned()).collect();
    if let Some(mode) = permission_mode_to_agent(permission_mode) {
        args.push("--permission-mode".to_owned());
        args.push(mode.to_owned());
    }
    args
}

impl Provider for FxProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Fx
    }

    fn program(&self) -> String {
        program()
    }

    fn launch_env_unset(&self) -> Vec<String> {
        // Permissions, model and effort flow through launch args, ACP config
        // options and the app's own settings; an inherited or overridden fx
        // variable must not silently override the session UI.
        vec![
            "FX_PERMISSION_MODE".to_owned(),
            "FX_MODEL".to_owned(),
            "FX_EFFORT".to_owned(),
        ]
    }

    fn launch_args(
        &self,
        _resume: Option<&str>,
        _effort: Option<&str>,
        permission_mode: PermissionMode,
    ) -> Vec<String> {
        launch_args(permission_mode)
    }

    fn permission_modes(&self) -> &'static [PermissionMode] {
        PERMISSION_MODES
    }

    fn adapter(&self, resume: Option<&str>) -> Box<dyn SessionAdapter> {
        Box::new(
            AcpAdapter::for_resume(AcpFlavor::Fx, resume)
                .with_permission_modes(permission_mode_from_agent),
        )
    }

    fn initial_lines(
        &self,
        _cwd: &Path,
        _resume: Option<&str>,
        _model: Option<&ModelInfo>,
        _permission_mode: PermissionMode,
    ) -> Vec<String> {
        initialize_line()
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

    fn set_model_line(&self, session_id: Option<&str>, model: &ModelInfo) -> Option<String> {
        Some(protocol::set_config_option_line(session_id?, "model", &model.id))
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

/// fx streams model/effort catalog refreshes when the client opts into
/// `_meta.fx.configOptionUpdates` during initialize.
fn initialize_line() -> Vec<String> {
    vec![protocol::initialize_line_with_capabilities(serde_json::json!({
        "fs": { "readTextFile": false, "writeTextFile": false },
        "_meta": { "fx": { "configOptionUpdates": true } }
    }))]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::events::{AttachmentKind, InputAttachment};

    #[test]
    fn launch_args_use_acp_with_permission_mode() {
        assert_eq!(
            launch_args(PermissionMode::Ask),
            vec!["acp", "--permission-mode", "ask"]
        );
        assert_eq!(
            launch_args(PermissionMode::Auto),
            vec!["acp", "--permission-mode", "auto"]
        );
        assert_eq!(
            launch_args(PermissionMode::FullAccess),
            vec!["acp", "--permission-mode", "full-access"]
        );
        assert_eq!(
            INSTANCE.launch_env_unset(),
            vec!["FX_PERMISSION_MODE", "FX_MODEL", "FX_EFFORT"]
        );
    }

    #[test]
    fn permission_modes_map_to_fx_native_values() {
        assert_eq!(permission_mode_from_agent("ask"), Some(PermissionMode::Ask));
        assert_eq!(permission_mode_from_agent("auto"), Some(PermissionMode::Auto));
        assert_eq!(
            permission_mode_from_agent("full-access"),
            Some(PermissionMode::FullAccess)
        );
        assert_eq!(permission_mode_from_agent("yolo"), Some(PermissionMode::FullAccess));
        assert_eq!(permission_mode_from_agent("plan"), None);
        assert_eq!(permission_mode_to_agent(PermissionMode::AcceptEdits), None);
        let (_, line) = INSTANCE
            .set_permission_mode_line(Some("fx-1"), Some("mode"), PermissionMode::Auto)
            .unwrap();
        assert!(line.contains("\"method\":\"session/set_config_option\""), "{line}");
        assert!(line.contains("\"configId\":\"mode\""), "{line}");
        assert!(line.contains("\"value\":\"auto\""), "{line}");
    }

    #[test]
    fn initialize_opts_into_fx_config_option_updates() {
        let initial = INSTANCE.initial_lines(
            Path::new("/tmp/work"),
            None,
            None,
            PermissionMode::Ask,
        );
        assert_eq!(initial.len(), 1);
        assert!(initial[0].contains("\"method\":\"initialize\""), "{}", initial[0]);
        assert!(initial[0].contains("\"configOptionUpdates\":true"), "{}", initial[0]);
    }

    #[test]
    fn session_open_uses_load_for_resume() {
        let cwd = Path::new("/tmp/work");
        let fresh = INSTANCE.session_open_line(cwd, None).unwrap();
        assert!(fresh.contains("\"session/new\""), "{fresh}");
        let resumed = INSTANCE.session_open_line(cwd, Some("fx-1")).unwrap();
        assert!(resumed.contains("\"session/load\"") && resumed.contains("fx-1"), "{resumed}");
    }

    #[test]
    fn model_and_effort_write_config_options() {
        let model = ModelInfo::from_observed("fake/fx-two");
        let line = INSTANCE.set_model_line(Some("s1"), &model).unwrap();
        assert!(line.contains("\"configId\":\"model\""), "{line}");
        assert!(line.contains("\"value\":\"fake/fx-two\""), "{line}");
        let line = INSTANCE
            .set_reasoning_effort_line(Some("s1"), None, "high")
            .unwrap();
        assert!(line.contains("\"configId\":\"effort\""), "{line}");
        assert!(line.contains("\"value\":\"high\""), "{line}");
    }

    #[test]
    fn attachments_send_inline_images() {
        let attachment = InputAttachment {
            name: "shot.png".to_owned(),
            mime: "image/png".to_owned(),
            kind: AttachmentKind::Image,
            path: Some("/tmp/work/shot.png".to_owned()),
            data: Some(vec![1, 2, 3]),
        };
        let line = INSTANCE
            .user_message_line_with_attachments(
                "describe",
                std::slice::from_ref(&attachment),
                Some("s1"),
                None,
                None,
            )
            .unwrap();
        assert!(line.contains("\"type\":\"image\""), "{line}");
        assert!(line.contains("\"mimeType\":\"image/png\""), "{line}");
    }
}
