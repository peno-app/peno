//! Provider abstraction.
//!
//! A provider knows how to launch its CLI, encode outbound lines, decode
//! stdout lines into [`AgentEvent`]s, and load saved session history. The UI
//! and state layers only depend on this trait, so adding Codex or Pi means
//! adding one module that implements [`Provider`] and registering it here.

use std::path::Path;

use serde_json::Value;

use super::events::{
    AgentEvent, AttachmentKind, EffortState, InputAttachment, ModelInfo, PermissionMode,
    PermissionOption,
};
use super::reducer::{Item, Reducer};

/// Identifies a provider (stored on sessions and in persisted state).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProviderKind {
    Claude,
    Pi,
    Codex,
    Qoder,
    CodeBuddy,
    Antigravity,
}

/// Every provider the app knows about.
pub const ALL_PROVIDERS: &[ProviderKind] = &[
    ProviderKind::Claude,
    ProviderKind::Pi,
    ProviderKind::Codex,
    ProviderKind::Qoder,
    ProviderKind::CodeBuddy,
    ProviderKind::Antigravity,
];

/// The provider used for new sessions unless the user picks another.
pub const DEFAULT_PROVIDER: ProviderKind = ProviderKind::Claude;

impl ProviderKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ProviderKind::Claude => "claude",
            ProviderKind::Pi => "pi",
            ProviderKind::Codex => "codex",
            ProviderKind::Qoder => "qoder",
            ProviderKind::CodeBuddy => "codebuddy",
            ProviderKind::Antigravity => "antigravity",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            ProviderKind::Claude => "Claude Code",
            ProviderKind::Pi => "Pi",
            ProviderKind::Codex => "Codex",
            ProviderKind::Qoder => "Qoder",
            ProviderKind::CodeBuddy => "CodeBuddy",
            ProviderKind::Antigravity => "Antigravity",
        }
    }

    /// Default CLI command name on the local machine.
    pub fn command(self) -> &'static str {
        match self {
            ProviderKind::Claude => "claude",
            ProviderKind::Pi => "pi",
            ProviderKind::Codex => "codex",
            ProviderKind::Qoder => "qodercli",
            ProviderKind::CodeBuddy => "codebuddy",
            ProviderKind::Antigravity => "agy",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        ALL_PROVIDERS
            .iter()
            .copied()
            .find(|kind| kind.as_str() == name)
    }
}

/// One-shot command that generates a short session title without opening a
/// session or exposing tools.
pub struct TitleInvocation {
    /// Arguments passed to the provider CLI.
    pub args: Vec<String>,
    /// Text written to stdin; `None` closes stdin immediately.
    pub stdin: Option<String>,
    /// Whether the CLI writes its final answer to the output file passed to
    /// `Provider::title_invocation` instead of stdout.
    pub read_output_file: bool,
}

/// Stateful per-session decoder for a provider's stdout lines.
///
/// Runs on the process supervisor task, so it must be `Send`.
pub trait SessionAdapter: Send {
    /// Decode one stdout line into zero or more [`AgentEvent`]s.
    fn parse_line(&mut self, line: &str) -> Vec<AgentEvent>;
}

/// A provider integration: launch args, wire encoding, decoding and history.
pub trait Provider: Send + Sync {
    fn kind(&self) -> ProviderKind;

    /// Executable to spawn (tests may override it via an env var).
    fn program(&self) -> String;

    /// Extra environment variables for the provider process (e.g. a local
    /// gateway and its key). Values are never logged.
    fn launch_env(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    /// Launch arguments, optionally resuming an existing session and
    /// carrying a reasoning effort and permission mode chosen at launch.
    fn launch_args(
        &self,
        resume: Option<&str>,
        effort: Option<&str>,
        permission_mode: PermissionMode,
    ) -> Vec<String>;

    /// Permission modes this provider offers for a session. Empty hides the
    /// composer's permission selector (e.g. Pi has no approval protocol yet).
    fn permission_modes(&self) -> &'static [PermissionMode];

    /// Permission mode for new sessions unless the user picks another.
    fn default_permission_mode(&self) -> PermissionMode {
        PermissionMode::Ask
    }

    /// Whether the permission mode is applied when the process starts (launch
    /// args or handshake), so changing it needs a fresh process.
    fn permission_mode_at_start(&self) -> bool {
        false
    }

    /// A fresh stdout line decoder for one session. `resume` lets ACP
    /// providers suppress the history replay emitted by `session/load`.
    fn adapter(&self, resume: Option<&str>) -> Box<dyn SessionAdapter>;

    /// Lines to send right after spawning (handshake, thread creation, ...).
    fn initial_lines(
        &self,
        cwd: &Path,
        resume: Option<&str>,
        model: Option<&ModelInfo>,
        permission_mode: PermissionMode,
    ) -> Vec<String> {
        let _ = (cwd, resume, model, permission_mode);
        Vec::new()
    }

    /// Wire line opening or loading a session after `initialize` completes
    /// (ACP). Returning `None` (the default) means no follow-up is needed.
    fn session_open_line(&self, cwd: &Path, resume: Option<&str>) -> Option<String> {
        let _ = (cwd, resume);
        None
    }

    /// Wire line (without trailing newline) starting a turn with a user message.
    /// `None` when the provider is not ready yet (e.g. its session id has not
    /// arrived); the caller queues the text and retries once it is known.
    fn user_message_line(
        &self,
        text: &str,
        session_id: Option<&str>,
        model: Option<&ModelInfo>,
        effort: Option<&str>,
    ) -> Option<String>;

    /// Wire line starting a turn with attached files/images. Providers that
    /// support image blocks override this; the default appends attachable
    /// file paths to the prompt text so the agent can read them.
    fn user_message_line_with_attachments(
        &self,
        text: &str,
        attachments: &[InputAttachment],
        session_id: Option<&str>,
        model: Option<&ModelInfo>,
        effort: Option<&str>,
    ) -> Option<String> {
        let prompt = prompt_with_attachment_paths(text, attachments);
        self.user_message_line(&prompt, session_id, model, effort)
    }

    /// Optional wire line asking for the provider's slash command catalog.
    fn commands_request_line(&self) -> Option<String> {
        None
    }

    /// Wire line allowing a tool call once. `raw_id` is the provider's original
    /// JSON-RPC id when it uses one (Codex). `None` when the provider has no
    /// interactive permission protocol.
    fn allow_line(&self, request_id: &str, raw_id: Option<&Value>, input: &Value)
    -> Option<String>;

    /// Wire line denying a tool call with a message for the model.
    fn deny_line(&self, request_id: &str, raw_id: Option<&Value>, message: &str) -> Option<String>;

    /// Wire line answering a permission request. Providers with a fixed
    /// allow/deny protocol can rely on the default implementation; ACP
    /// providers choose one of the agent's offered `options` by `kind` and
    /// echo its original `option_id`.
    fn permission_line(
        &self,
        request_id: &str,
        raw_id: Option<&Value>,
        input: &Value,
        options: &[PermissionOption],
        allow: bool,
        always: bool,
        message: &str,
    ) -> Option<String> {
        let _ = (options, always);
        if allow {
            self.allow_line(request_id, raw_id, input)
        } else {
            self.deny_line(request_id, raw_id, message)
        }
    }

    /// Wire line asking to interrupt the current turn.
    fn interrupt_line(&self, session_id: Option<&str>, turn_id: Option<&str>) -> Option<String>;

    /// Wire line asking for the provider's model catalog. The adapter answers
    /// with [`AgentEvent::ModelsListed`]. Empty when the catalog arrives with
    /// session creation (ACP).
    fn models_request_line(&self) -> String;

    /// Wire line switching the session's model, when the provider has a live
    /// switch command. `None` when the model is carried by the next turn
    /// instead (Codex) or before the session id is known.
    fn set_model_line(&self, session_id: Option<&str>, model: &ModelInfo) -> Option<String>;

    /// Wire line switching the reasoning effort for subsequent turns, when
    /// the provider supports changing it live. `config_id` is the live config
    /// option id reported by ACP providers. `None` for providers whose effort
    /// is carried by launch args or the next turn.
    fn set_reasoning_effort_line(
        &self,
        _session_id: Option<&str>,
        _config_id: Option<&str>,
        _effort: &str,
    ) -> Option<String> {
        None
    }

    /// Wire line asking the provider for its available reasoning effort levels.
    fn efforts_request_line(&self) -> Option<String> {
        None
    }

    /// Whether the reasoning effort is fixed by process launch arguments.
    fn effort_in_launch_args(&self) -> bool {
        false
    }

    /// Whether a live effort command must wait for the session handshake (ACP).
    fn defers_effort_until_session(&self) -> bool {
        false
    }

    /// Whether the effort option is tied to the active model, so a model
    /// switch invalidates the old options until the agent reports new ones.
    fn effort_tracks_model_config(&self) -> bool {
        false
    }

    /// The effort choices known before the provider reports any.
    fn default_effort_state(&self) -> EffortState {
        EffortState::default()
    }

    /// Whether a selected model has to wait until the provider has created or
    /// loaded its session id (ACP).
    fn defers_model_until_session(&self) -> bool {
        false
    }

    /// Whether a user prompt must wait until the provider's session handshake
    /// completed (`initialize` + `session/new|load` responded).
    fn defers_prompt_until_session_ready(&self) -> bool {
        false
    }

    /// Session ids with saved history for `cwd`, most recent first.
    fn list_sessions(&self, cwd: &Path) -> Vec<String>;

    /// Up to `limit` newest session ids for `cwd`; providers with expensive
    /// session lists can stop early instead of collecting every match.
    fn recent_sessions(&self, cwd: &Path, limit: usize) -> Vec<String> {
        let mut sessions = self.list_sessions(cwd);
        sessions.truncate(limit);
        sessions
    }

    /// Build a lightweight, tool-free, no-session one-shot command used to
    /// regenerate a session title. `None` when the provider cannot run one.
    fn title_invocation(
        &self,
        _system: &str,
        _user: &str,
        _model: Option<&ModelInfo>,
        _output_file: &str,
    ) -> Option<TitleInvocation> {
        None
    }

    /// Load saved history for `session_id`: a replayed reducer and timeline.
    /// `None` when there is no saved history.
    fn load_history(&self, cwd: &Path, session_id: &str) -> Option<LoadedHistory>;

    /// Re-read context usage from a saved transcript without replaying it.
    fn session_usage(&self, cwd: &Path, session_id: &str) -> Option<HistoryUsage> {
        let _ = (cwd, session_id);
        None
    }
}

/// Context usage recovered from a saved transcript.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HistoryUsage {
    pub context_tokens: Option<u64>,
    pub context_window: Option<u64>,
    /// Provider-reported fraction of the context window used (Qoder), when
    /// the window itself is not reported.
    pub context_ratio: Option<f64>,
}

/// Saved history replayed into a timeline, plus the transcript's last context usage.
pub struct LoadedHistory {
    pub reducer: Reducer,
    pub items: Vec<Item>,
    pub usage: HistoryUsage,
}

/// Look up the provider for `kind`.
pub fn provider(kind: ProviderKind) -> &'static dyn Provider {
    match kind {
        ProviderKind::Claude => &super::claude::INSTANCE,
        ProviderKind::Pi => &super::pi::INSTANCE,
        ProviderKind::Codex => &super::codex::INSTANCE,
        ProviderKind::Qoder => &super::qoder::INSTANCE,
        ProviderKind::CodeBuddy => &super::codebuddy::INSTANCE,
        ProviderKind::Antigravity => &super::antigravity::INSTANCE,
    }
}

/// Append `@path` references for attachments to the text prompt. Providers
/// with native image blocks use their own override instead.
pub fn prompt_with_attachment_paths(text: &str, attachments: &[InputAttachment]) -> String {
    let lines: Vec<String> = attachments
        .iter()
        .filter_map(|attachment| {
            attachment.path.as_ref().map(|path| {
                if attachment.kind == AttachmentKind::Image {
                    format!("[image: {}] @{}", attachment.name, path)
                } else {
                    format!("@{}", path)
                }
            })
        })
        .collect();
    if lines.is_empty() {
        return text.to_owned();
    }
    let mut prompt = text.to_owned();
    if !prompt.trim().is_empty() {
        prompt.push_str("\n\n");
    }
    prompt.push_str("Attached files:\n");
    for line in lines {
        prompt.push_str("- ");
        prompt.push_str(&line);
        prompt.push('\n');
    }
    prompt.trim_end().to_owned()
}

/// Minimal standard base64 encoder (no external dependency).
pub fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::events::AttachmentKind;

    #[test]
    fn base64_encodes_padded_and_unpadded_inputs() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"hello world"), "aGVsbG8gd29ybGQ=");
    }

    #[test]
    fn attachment_paths_are_appended_to_prompt() {
        let attachments = vec![
            InputAttachment {
                name: "notes.txt".to_owned(),
                mime: "text/plain".to_owned(),
                kind: AttachmentKind::Text,
                path: Some("notes.txt".to_owned()),
                data: None,
            },
            InputAttachment {
                name: "shot.png".to_owned(),
                mime: "image/png".to_owned(),
                kind: AttachmentKind::Image,
                path: Some("shot.png".to_owned()),
                data: None,
            },
        ];
        let prompt = prompt_with_attachment_paths("check these", &attachments);
        assert!(prompt.starts_with("check these\n\nAttached files:\n- @notes.txt"));
        assert!(prompt.contains("[image: shot.png] @shot.png"));
    }
}
