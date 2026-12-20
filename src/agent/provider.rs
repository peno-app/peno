//! Provider abstraction.
//!
//! A provider knows how to launch its CLI, encode outbound lines, decode
//! stdout lines into [`AgentEvent`]s, and load saved session history. The UI
//! and state layers only depend on this trait, so adding Codex or Pi means
//! adding one module that implements [`Provider`] and registering it here.

use std::path::Path;

use serde_json::Value;

use super::events::{AgentEvent, ModelInfo};
use super::reducer::{Item, Reducer};

/// Identifies a provider (stored on sessions and in persisted state).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProviderKind {
    Claude,
    Pi,
}

/// Every provider the app knows about.
pub const ALL_PROVIDERS: &[ProviderKind] = &[ProviderKind::Claude, ProviderKind::Pi];

/// The provider used for new sessions unless the user picks another.
pub const DEFAULT_PROVIDER: ProviderKind = ProviderKind::Claude;

impl ProviderKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ProviderKind::Claude => "claude",
            ProviderKind::Pi => "pi",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            ProviderKind::Claude => "Claude Code",
            ProviderKind::Pi => "Pi",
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

    /// A fresh stdout line decoder for one session.
    fn adapter(&self) -> Box<dyn SessionAdapter>;

    /// Lines to send right after spawning (e.g. a state handshake). Empty by default.
    fn initial_lines(&self) -> Vec<String> {
        Vec::new()
    }

    /// Wire line (without trailing newline) for a user message.
    fn user_message_line(&self, text: &str) -> String;

    /// Wire line allowing a tool call once. `None` when the provider has no
    /// interactive permission protocol.
    fn allow_line(&self, request_id: &str, input: &Value) -> Option<String>;

    /// Wire line denying a tool call with a message for the model. `None` when
    /// the provider has no interactive permission protocol.
    fn deny_line(&self, request_id: &str, message: &str) -> Option<String>;

    /// Wire line asking to interrupt the current turn.
    fn interrupt_line(&self) -> String;

    /// Wire line asking for the provider's model catalog. The adapter answers
    /// with [`AgentEvent::ModelsListed`].
    fn models_request_line(&self) -> String;

    /// Wire line switching the session's model.
    fn set_model_line(&self, model: &ModelInfo) -> String;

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
    }
}
