//! DeepSeek Harness (dsh) provider: launches `dsh --profile acp` and speaks ACP over stdio.

pub mod history;
pub mod quota;

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use super::acp::{AcpAdapter, AcpFlavor, protocol};
use super::events::{ModelInfo, PermissionMode};
use super::provider::{LoadedHistory, PermissionAnswer, Provider, ProviderKind, SessionAdapter};

pub static INSTANCE: DshProvider = DshProvider;

pub struct DshProvider;

/// ACP server over stdio (`dsh --profile acp`).
pub const BASE_ARGS: &[&str] = &["--profile", "acp"];

/// DeepSeek Harness advertises no native permission modes over ACP, so Ask
/// follows agent requests and Full access is host-enforced by auto-answering.
const PERMISSION_MODES: &[PermissionMode] = &[PermissionMode::Ask, PermissionMode::FullAccess];

/// Executable: `dsh` from PATH by default; tests override with `NSH_DSH_BIN`.
pub fn program() -> String {
    std::env::var("NSH_DSH_BIN")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "dsh".to_owned())
}

pub fn launch_args() -> Vec<String> {
    BASE_ARGS.iter().map(|arg| (*arg).to_owned()).collect()
}

impl Provider for DshProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Dsh
    }

    fn program(&self) -> String {
        program()
    }

    fn launch_env_unset(&self) -> Vec<String> {
        // DSH uses this for its own sandbox/approval policy; Chat permissions
        // flow through ACP, so an inherited or overridden value must not leak in.
        vec!["DSH_PERMISSION_MODE".to_owned()]
    }

    fn catalog_probe_args(&self, dir: &Path) -> Vec<String> {
        // Every session/new persists a DSH session and there is no
        // session/delete; redirect probe persistence out of the user's history.
        let sessions = dir.join("sessions");
        if fs::create_dir_all(&sessions).is_err() {
            return Vec::new();
        }
        let patch = json!([
            {
                "id": "session-persistence-jsonl",
                "config": { "root": sessions.to_string_lossy() }
            },
            { "id": "session-query-sqlite", "disabled": true }
        ]);
        let patch_path = dir.join("session-persistence.patch.json");
        if fs::write(&patch_path, patch.to_string()).is_err() {
            return Vec::new();
        }
        vec![
            "--patch".to_owned(),
            patch_path.to_string_lossy().into_owned(),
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
        Box::new(AcpAdapter::for_resume(AcpFlavor::Dsh, resume))
    }

    fn initial_lines(
        &self,
        _cwd: &Path,
        _resume: Option<&str>,
        _model: Option<&ModelInfo>,
        _permission_mode: PermissionMode,
    ) -> Vec<String> {
        vec![protocol::initialize_line()]
    }

    fn session_open_line(&self, cwd: &Path, resume: Option<&str>) -> Option<String> {
        Some(match resume {
            Some(id) => protocol::session_resume_line(cwd, id),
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
            config_id.unwrap_or("reasoning_effort"),
            effort,
        ))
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
    use crate::agent::events::{AttachmentKind, InputAttachment};

    #[test]
    fn launch_args_use_the_acp_profile() {
        assert_eq!(launch_args(), vec!["--profile", "acp"]);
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
    fn session_open_uses_resume_instead_of_load() {
        let cwd = Path::new("/tmp/work");
        let fresh = INSTANCE.session_open_line(cwd, None).unwrap();
        assert!(fresh.contains("\"session/new\""), "{fresh}");
        let resumed = INSTANCE.session_open_line(cwd, Some("dsh-1")).unwrap();
        assert!(resumed.contains("\"session/resume\""), "{resumed}");
        assert!(!resumed.contains("\"session/load\""), "{resumed}");
        assert!(resumed.contains("\"sessionId\":\"dsh-1\""), "{resumed}");
    }

    #[test]
    fn model_and_effort_write_config_options() {
        let model = ModelInfo::from_observed("[\"deepseek-official\",\"deepseek-flash\"]");
        let line = INSTANCE.set_model_line(Some("s1"), &model).unwrap();
        assert!(line.contains("\"configId\":\"model\""), "{line}");
        assert!(
            line.contains("\"value\":\"[\\\"deepseek-official\\\",\\\"deepseek-flash\\\"]\""),
            "{line}"
        );
        let line = INSTANCE
            .set_reasoning_effort_line(Some("s1"), None, "max")
            .unwrap();
        assert!(line.contains("\"configId\":\"reasoning_effort\""), "{line}");
        assert!(line.contains("\"value\":\"max\""), "{line}");
    }

    #[test]
    fn attachments_use_path_references_not_inline_images() {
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
        assert!(line.contains("@/tmp/work/shot.png"), "{line}");
        assert!(!line.contains("\"type\":\"image\""), "{line}");
    }

    #[test]
    fn probe_args_redirect_session_persistence() {
        let dir = tempfile::tempdir().unwrap();
        let args = INSTANCE.catalog_probe_args(dir.path());
        assert_eq!(args[0], "--patch");
        let patch = std::fs::read_to_string(&args[1]).unwrap();
        assert!(patch.contains("session-persistence-jsonl"), "{patch}");
        assert!(patch.contains("session-query-sqlite"), "{patch}");
        assert!(dir.path().join("sessions").is_dir());
    }
}
