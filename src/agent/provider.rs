//! Provider abstraction.
//!
//! A provider knows how to launch its CLI, encode outbound lines, decode
//! stdout lines into [`AgentEvent`]s, and load saved session history. The UI
//! and state layers only depend on this trait, so adding Codex or Pi means
//! adding one module that implements [`Provider`] and registering it here.

use std::path::Path;

use serde_json::Value;

use super::events::{AgentEvent, ModelInfo, PermissionOption};
use super::reducer::{Item, Reducer};

/// Identifies a provider (stored on sessions and in persisted state).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProviderKind {
    Claude,
    Pi,
    Codex,
    Qoder,
    CodeBuddy,
}

/// Every provider the app knows about.
pub const ALL_PROVIDERS: &[ProviderKind] = &[
    ProviderKind::Claude,
    ProviderKind::Pi,
    ProviderKind::Codex,
    ProviderKind::Qoder,
    ProviderKind::CodeBuddy,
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
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            ProviderKind::Claude => "Claude Code",
            ProviderKind::Pi => "Pi",
            ProviderKind::Codex => "Codex",
            ProviderKind::Qoder => "Qoder",
            ProviderKind::CodeBuddy => "CodeBuddy",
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
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        ALL_PROVIDERS
            .iter()
            .copied()
            .find(|kind| kind.as_str() == name)
    }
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

    /// Launch arguments, optionally resuming an existing session.
    fn launch_args(&self, resume: Option<&str>) -> Vec<String>;

    /// A fresh stdout line decoder for one session. `resume` lets ACP
    /// providers suppress the history replay emitted by `session/load`.
    fn adapter(&self, resume: Option<&str>) -> Box<dyn SessionAdapter>;

    /// Lines to send right after spawning (handshake, thread creation, ...).
    fn initial_lines(
        &self,
        cwd: &Path,
        resume: Option<&str>,
        model: Option<&ModelInfo>,
    ) -> Vec<String> {
        let _ = (cwd, resume, model);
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
    ) -> Option<String>;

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

    /// Load saved history for `session_id`: a replayed reducer and timeline.
    /// `None` when there is no saved history.
    fn load_history(&self, cwd: &Path, session_id: &str) -> Option<(Reducer, Vec<Item>)>;
}

/// Look up the provider for `kind`.
pub fn provider(kind: ProviderKind) -> &'static dyn Provider {
    match kind {
        ProviderKind::Claude => &super::claude::INSTANCE,
        ProviderKind::Pi => &super::pi::INSTANCE,
        ProviderKind::Codex => &super::codex::INSTANCE,
        ProviderKind::Qoder => &super::qoder::INSTANCE,
        ProviderKind::CodeBuddy => &super::codebuddy::INSTANCE,
    }
}
