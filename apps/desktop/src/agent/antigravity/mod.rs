//! Antigravity provider: launches `agy acp` and speaks ACP over stdio.

pub mod history;

use std::path::Path;
use std::process::Command;
use std::sync::OnceLock;

use serde_json::Value;

use super::acp::{AcpAdapter, AcpFlavor, protocol};
use super::events::{
    AttachmentKind, InputAttachment, ModelInfo, PermissionMode, PermissionOption,
};
use super::provider::{
    base64_encode, prompt_with_attachment_paths, LoadedHistory, Provider, ProviderKind,
    SessionAdapter,
};

pub static INSTANCE: AntigravityProvider = AntigravityProvider;

pub struct AntigravityProvider;

/// ACP server over stdio.
pub const BASE_ARGS: &[&str] = &["acp"];

const PERMISSION_MODES: &[PermissionMode] = &[PermissionMode::Ask, PermissionMode::FullAccess];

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

/// Environment and launch flags from a local magpie install wrapping `agy`.
struct MagpieLaunch {
    args_prefix: Vec<String>,
    env: Vec<(String, String)>,
}

fn magpie_binary() -> Option<String> {
    if let Some(path) = std::env::var("MAGPIE_BIN")
        .ok()
        .filter(|value| !value.trim().is_empty())
    {
        return Some(path);
    }
    let mut candidates = vec![
        "/Applications/magpie.app/Contents/MacOS/magpie".to_owned(),
        "/opt/homebrew/bin/magpie".to_owned(),
        "/usr/local/bin/magpie".to_owned(),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        candidates.push(
            Path::new(&home)
                .join("Applications/magpie.app/Contents/MacOS/magpie")
                .to_string_lossy()
                .into_owned(),
        );
    }
    candidates
        .into_iter()
        .find(|path| Path::new(path).is_file())
}

/// Shells out to `magpie agy env`, the same source the user's shell wrapper
/// uses for `agy`. Skipped when tests override the binary.
fn magpie_launch() -> Option<&'static MagpieLaunch> {
    static MAGPIE: OnceLock<Option<MagpieLaunch>> = OnceLock::new();
    MAGPIE
        .get_or_init(|| {
            if std::env::var("NSH_ANTIGRAVITY_BIN")
                .ok()
                .is_some_and(|value| !value.trim().is_empty())
            {
                return None;
            }
            let binary = magpie_binary()?;
            let output = Command::new(binary).args(["agy", "env"]).output().ok()?;
            if !output.status.success() {
                return None;
            }
            parse_magpie_env(&String::from_utf8_lossy(&output.stdout))
        })
        .as_ref()
}

fn parse_magpie_env(output: &str) -> Option<MagpieLaunch> {
    let mut env = Vec::new();
    let mut settings = None;
    let mut model = None;
    for line in output.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match key {
            "GEMINI_API_KEY" | "GOOGLE_GEMINI_BASE_URL" => {
                env.push((key.to_owned(), value.to_owned()));
            }
            "settings" => settings = Some(value.to_owned()),
            "model" => model = Some(value.to_owned()),
            _ => {}
        }
    }
    if env.is_empty() {
        return None;
    }
    let mut args_prefix = Vec::new();
    if let Some(settings) = settings.filter(|path| Path::new(path).is_file()) {
        args_prefix.push("--settings".to_owned());
        args_prefix.push(settings);
        if let Some(model) = model {
            args_prefix.push("--model".to_owned());
            args_prefix.push(model);
        }
    }
    Some(MagpieLaunch { args_prefix, env })
}

/// ACP `authenticate` method used when a Gemini API key is available.
fn auth_method() -> Option<&'static str> {
    let has_key = magpie_launch().is_some()
        || std::env::var("GEMINI_API_KEY")
            .ok()
            .is_some_and(|value| !value.trim().is_empty());
    has_key.then_some("gemini-api-key")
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
        let mut args = magpie_launch()
            .map(|launch| launch.args_prefix.clone())
            .unwrap_or_default();
        args.extend(launch_args());
        args
    }

    fn launch_env(&self) -> Vec<(String, String)> {
        magpie_launch()
            .map(|launch| launch.env.clone())
            .unwrap_or_default()
    }

    fn permission_modes(&self) -> &'static [PermissionMode] {
        PERMISSION_MODES
    }

    fn adapter(&self, resume: Option<&str>) -> Box<dyn SessionAdapter> {
        let mut adapter = AcpAdapter::for_resume(AcpFlavor::Antigravity, resume);
        if let Some(method) = auth_method() {
            adapter = adapter.with_auth(method);
        }
        Box::new(adapter)
    }

    fn initial_lines(
        &self,
        cwd: &Path,
        resume: Option<&str>,
        _model: Option<&ModelInfo>,
        _permission_mode: PermissionMode,
    ) -> Vec<String> {
        let _ = (cwd, resume);
        let mut lines = vec![protocol::initialize_line()];
        if let Some(method) = auth_method() {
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

    fn defers_effort_until_session(&self) -> bool {
        true
    }

    fn set_model_line(&self, session_id: Option<&str>, model: &ModelInfo) -> Option<String> {
        Some(protocol::set_model_line(session_id?, &model.id))
    }

    fn defers_model_until_session(&self) -> bool {
        true
    }

    fn defers_prompt_until_session_ready(&self) -> bool {
        true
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
        assert!(initial.first().unwrap().contains("\"method\":\"initialize\""));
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
    fn magpie_env_keeps_gateway_and_settings_flags() {
        let settings = std::env::temp_dir().join(format!(
            "nsh-antigravity-magpie-settings-{}.json",
            std::process::id()
        ));
        std::fs::write(&settings, "{}").unwrap();
        let output = format!(
            "GEMINI_API_KEY=secret\nGOOGLE_GEMINI_BASE_URL=http://127.0.0.1:3425\nsettings={}\nmodel=magpie/provider/model\n",
            settings.display()
        );
        let launch = parse_magpie_env(&output).expect("magpie launch");
        assert_eq!(
            launch.env,
            vec![
                ("GEMINI_API_KEY".to_owned(), "secret".to_owned()),
                (
                    "GOOGLE_GEMINI_BASE_URL".to_owned(),
                    "http://127.0.0.1:3425".to_owned()
                ),
            ]
        );
        assert_eq!(
            launch.args_prefix,
            vec![
                "--settings".to_owned(),
                settings.to_string_lossy().into_owned(),
                "--model".to_owned(),
                "magpie/provider/model".to_owned(),
            ]
        );
        let _ = std::fs::remove_file(settings);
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
