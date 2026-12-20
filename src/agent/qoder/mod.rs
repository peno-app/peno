//! Qoder provider: launches `qodercli --acp` and speaks ACP over stdio.

pub mod history;

use std::path::Path;

use serde_json::Value;

use super::acp::{AcpAdapter, AcpFlavor, protocol};
use super::events::{ModelInfo, PermissionOption};
use super::provider::{Provider, ProviderKind, SessionAdapter};
use super::reducer::{Item, Reducer};

pub static INSTANCE: QoderProvider = QoderProvider;

pub struct QoderProvider;

/// ACP server; default permission mode is `auto` (per product decision).
pub const BASE_ARGS: &[&str] = &["--acp", "--permission-mode", "auto"];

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

    fn launch_args(&self, _resume: Option<&str>) -> Vec<String> {
        launch_args()
    }

    fn adapter(&self, resume: Option<&str>) -> Box<dyn SessionAdapter> {
        Box::new(AcpAdapter::new(AcpFlavor::Qoder, resume.is_some()))
    }

    fn initial_lines(
        &self,
        cwd: &Path,
        resume: Option<&str>,
        _model: Option<&ModelInfo>,
    ) -> Vec<String> {
        let session_line = match resume {
            Some(id) => protocol::session_load_line(cwd, id),
            None => protocol::session_new_line(cwd),
        };
        vec![protocol::initialize_line(), session_line]
    }

    fn user_message_line(
        &self,
        text: &str,
        session_id: Option<&str>,
        _model: Option<&ModelInfo>,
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

    fn permission_line(
        &self,
        _request_id: &str,
        raw_id: Option<&Value>,
        _input: &Value,
        options: &[PermissionOption],
        allow: bool,
        always: bool,
        _message: &str,
    ) -> Option<String> {
        let raw_id = raw_id?;
        let option_id = protocol::select_option(options, allow, always);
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
        Some(protocol::set_model_line(session_id?, &model.id))
    }

    fn defers_model_until_session(&self) -> bool {
        true
    }

    fn list_sessions(&self, cwd: &Path) -> Vec<String> {
        history::list_sessions(cwd)
    }

    fn load_history(&self, cwd: &Path, session_id: &str) -> Option<(Reducer, Vec<Item>)> {
        history::load_session_history(cwd, session_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_args_use_acp_and_auto_permission_mode() {
        let args = launch_args();
        assert_eq!(args, vec!["--acp", "--permission-mode", "auto"]);
        assert!(!args.contains(&"--verbose".to_owned()));
        assert!(!args.contains(&"--permission-prompt-tool".to_owned()));
    }

    #[test]
    fn initial_lines_initialize_then_new_or_load() {
        let cwd = Path::new("/tmp/project");
        let fresh = INSTANCE.initial_lines(cwd, None, None);
        assert_eq!(fresh.len(), 2);
        assert!(fresh[0].contains("\"method\":\"initialize\""));
        assert!(fresh[1].contains("\"method\":\"session/new\""));
        assert!(fresh[1].contains("/tmp/project"));

        let resumed = INSTANCE.initial_lines(cwd, Some("sid-1"), None);
        assert!(resumed[1].contains("\"method\":\"session/load\""));
        assert!(resumed[1].contains("sid-1"));
    }
}
