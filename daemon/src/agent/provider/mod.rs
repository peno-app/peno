//! Provider abstraction.
//!
//! A provider knows how to launch its CLI, encode outbound lines, decode
//! stdout lines into [`AgentEvent`]s, and load saved session history. The UI
//! and state layers only depend on this trait, so adding Codex or Pi means
//! adding one module that implements [`Provider`] and registering it here.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::events::{
    AgentEvent, AttachmentKind, EffortState, InputAttachment, ModelInfo, PermissionMode,
    PermissionOption,
};
use super::reducer::{Item, Reducer};
use crate::proxy::ProxyConfig;

/// Identifies a provider (stored on sessions and in persisted state).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
    Claude,
    Pi,
    Codex,
    Qoder,
    CodeBuddy,
    Antigravity,
    CommandCode,
    OpenCode,
    Dsh,
    Fx,
}

/// Every provider the app knows about.
pub const ALL_PROVIDERS: &[ProviderKind] = &[
    ProviderKind::Claude,
    ProviderKind::Pi,
    ProviderKind::Codex,
    ProviderKind::Qoder,
    ProviderKind::CodeBuddy,
    ProviderKind::Antigravity,
    ProviderKind::CommandCode,
    ProviderKind::OpenCode,
    ProviderKind::Dsh,
    ProviderKind::Fx,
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
            ProviderKind::CommandCode => "commandcode",
            ProviderKind::OpenCode => "opencode",
            ProviderKind::Dsh => "dsh",
            ProviderKind::Fx => "fx",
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
            ProviderKind::CommandCode => "Command Code",
            ProviderKind::OpenCode => "OpenCode",
            ProviderKind::Dsh => "DeepSeek Harness",
            ProviderKind::Fx => "fx",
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
            ProviderKind::CommandCode => "command-code",
            ProviderKind::OpenCode => "opencode",
            ProviderKind::Dsh => "dsh",
            ProviderKind::Fx => "fx",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        ALL_PROVIDERS
            .iter()
            .copied()
            .find(|kind| kind.as_str() == name)
    }

    /// How long a listed catalog is trusted before another probe is due.
    /// Dynamic agents list models from external configs/accounts/services, so
    /// they need a shorter window than static local CLI catalogs.
    pub fn model_catalog_ttl_ms(self) -> u64 {
        match self {
            ProviderKind::Pi | ProviderKind::Codex | ProviderKind::OpenCode => 15 * 60 * 1000,
            ProviderKind::CommandCode | ProviderKind::Antigravity => 60 * 60 * 1000,
            ProviderKind::Claude
            | ProviderKind::Qoder
            | ProviderKind::CodeBuddy
            | ProviderKind::Dsh
            | ProviderKind::Fx => 6 * 60 * 60 * 1000,
        }
    }

    /// Exponential backoff after a failed/empty catalog probe, capped at 15m.
    pub fn catalog_failure_delay_ms(self, consecutive_failures: u32) -> u64 {
        const BASE_MS: u64 = 30 * 1000;
        const MAX_MS: u64 = 15 * 60 * 1000;
        let exponent = consecutive_failures.saturating_sub(1).min(10);
        BASE_MS.saturating_mul(1u64 << exponent).min(MAX_MS)
    }

    /// Launch and handshake capability flags for this provider kind.
    pub fn capabilities(self) -> ProviderCapabilities {
        match self {
            ProviderKind::Claude => ProviderCapabilities {
                permission_mode_at_start: true,
                effort_in_launch_args: true,
                ..ProviderCapabilities::NONE
            },
            ProviderKind::Pi => ProviderCapabilities::NONE,
            ProviderKind::Codex => ProviderCapabilities {
                permission_mode_at_start: true,
                ..ProviderCapabilities::NONE
            },
            ProviderKind::Qoder | ProviderKind::CodeBuddy => ProviderCapabilities {
                effort_tracks_model_config: true,
                ..ProviderCapabilities::ACP
            },
            ProviderKind::Antigravity => ProviderCapabilities::ACP,
            ProviderKind::CommandCode
            | ProviderKind::OpenCode
            | ProviderKind::Dsh
            | ProviderKind::Fx => ProviderCapabilities {
                effort_tracks_model_config: true,
                ..ProviderCapabilities::ACP
            },
        }
    }
}

/// Launch and handshake capabilities shared by every provider of one kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderCapabilities {
    pub reports_effort_with_models: bool,
    pub permission_mode_at_start: bool,
    pub defers_permission_mode_until_session: bool,
    pub effort_in_launch_args: bool,
    pub defers_effort_until_session: bool,
    pub effort_tracks_model_config: bool,
    pub defers_model_until_session: bool,
    pub defers_prompt_until_session_ready: bool,
}

impl ProviderCapabilities {
    const NONE: Self = Self {
        reports_effort_with_models: false,
        permission_mode_at_start: false,
        defers_permission_mode_until_session: false,
        effort_in_launch_args: false,
        defers_effort_until_session: false,
        effort_tracks_model_config: false,
        defers_model_until_session: false,
        defers_prompt_until_session_ready: false,
    };

    /// ACP profile: the catalog probe also lists efforts and every session
    /// mutation waits for the session handshake.
    const ACP: Self = Self {
        reports_effort_with_models: true,
        permission_mode_at_start: false,
        defers_permission_mode_until_session: true,
        effort_in_launch_args: false,
        defers_effort_until_session: true,
        effort_tracks_model_config: false,
        defers_model_until_session: true,
        defers_prompt_until_session_ready: true,
    };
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

/// How a provider accepts a user message injected into the running turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SteerMode {
    /// The provider has no way to take a message mid-turn.
    Unsupported,
    /// Sending the wire line is enough; the CLI accepts or queues it itself.
    FireAndForget,
    /// The provider answers with an acknowledgement mapped to
    /// [`crate::agent::events::AgentEvent::SteerSettled`].
    Acknowledged,
}

/// One tool-permission decision encoded for a provider.
pub struct PermissionAnswer<'a> {
    pub request_id: &'a str,
    pub raw_id: Option<&'a Value>,
    pub input: &'a Value,
    pub options: &'a [PermissionOption],
    pub allow: bool,
    pub always: bool,
    /// Explicitly chosen option id, overriding the allow/always lookup.
    pub selected: Option<&'a str>,
    pub message: &'a str,
    /// Provider-suggested permission updates applied when allowing for the
    /// session (empty unless the provider supplied suggestions).
    pub permission_suggestions: &'a [Value],
}

/// One question-prompt answer set encoded for a provider.
pub struct QuestionAnswer<'a> {
    pub request_id: &'a str,
    pub raw_id: Option<&'a Value>,
    /// Original request input, for providers that echo it back with the answers.
    pub input: &'a Value,
    /// `None` means the user cancelled/declined; otherwise `(question key, value)`
    /// where the value is a string or a string array for multi-select prompts.
    pub answers: Option<&'a [(String, Value)]>,
    /// Provider session id, for protocols that address sessions when answering.
    pub session_id: Option<&'a str>,
    /// Tool call id of the question prompt, when the provider reports one.
    pub tool_use_id: Option<&'a str>,
    /// Whether the questions arrived through a `session/request_permission`.
    pub via_permission: bool,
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

    /// Fallback environment before user launch overrides are layered on top.
    fn launch_env_for(&self, launch: &LaunchConfig) -> Vec<(String, String)> {
        let _ = launch;
        self.launch_env()
    }

    /// Environment keys removed from the child, including inherited values.
    fn launch_env_unset(&self) -> Vec<String> {
        Vec::new()
    }

    /// Extra launch arguments for the disposable model-catalog probe; `dir`
    /// is a per-probe temporary directory the provider may populate.
    fn catalog_probe_args(&self, dir: &Path) -> Vec<String> {
        let _ = dir;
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

    /// Provider launch arguments after considering user overrides.
    fn launch_args_for(
        &self,
        resume: Option<&str>,
        effort: Option<&str>,
        permission_mode: PermissionMode,
        launch: &LaunchConfig,
    ) -> Vec<String> {
        let _ = launch;
        self.launch_args(resume, effort, permission_mode)
    }

    /// Whether the provider's model-catalog probe also reports reasoning
    /// effort options (ACP `session/new` responses carry both).
    fn reports_effort_with_models(&self) -> bool {
        self.kind().capabilities().reports_effort_with_models
    }

    /// Permission modes this provider offers for a session. Empty hides the
    /// composer's permission selector (e.g. Pi has no approval protocol yet).
    fn permission_modes(&self) -> &'static [PermissionMode];

    /// Map a provider-native permission mode id (for example from an approval's
    /// permission suggestions) back to the provider-neutral mode.
    fn permission_mode_from_agent_id(&self, _id: &str) -> Option<PermissionMode> {
        None
    }

    /// Permission mode for new sessions unless the user picks another.
    fn default_permission_mode(&self) -> PermissionMode {
        PermissionMode::Auto
    }

    /// Whether the permission mode is applied when the process starts (launch
    /// args or handshake), so changing it needs a fresh process.
    fn permission_mode_at_start(&self) -> bool {
        self.kind().capabilities().permission_mode_at_start
    }

    /// A fresh stdout line decoder for one session. `resume` lets ACP
    /// providers suppress the history replay emitted by `session/load`.
    fn adapter(&self, resume: Option<&str>) -> Box<dyn SessionAdapter>;

    /// Adapter after considering user launch overrides (auth method, ...).
    fn adapter_for(&self, resume: Option<&str>, launch: &LaunchConfig) -> Box<dyn SessionAdapter> {
        let _ = launch;
        self.adapter(resume)
    }

    /// Handshake lines for a standalone model-catalog probe process. The
    /// default matches a fresh session; providers whose probe needs no
    /// session can drop extra steps (Codex skips thread creation).
    fn catalog_initial_lines(
        &self,
        cwd: &Path,
        permission_mode: PermissionMode,
        launch: &LaunchConfig,
    ) -> Vec<String> {
        self.initial_lines_for(cwd, None, None, permission_mode, launch)
    }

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

    /// Handshake lines after considering user launch overrides.
    fn initial_lines_for(
        &self,
        cwd: &Path,
        resume: Option<&str>,
        model: Option<&ModelInfo>,
        permission_mode: PermissionMode,
        launch: &LaunchConfig,
    ) -> Vec<String> {
        let _ = launch;
        self.initial_lines(cwd, resume, model, permission_mode)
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
    fn permission_line(&self, answer: &PermissionAnswer<'_>) -> Option<String> {
        let _ = (answer.options, answer.always, answer.selected);
        if answer.allow {
            self.allow_line(answer.request_id, answer.raw_id, answer.input)
        } else {
            self.deny_line(answer.request_id, answer.raw_id, answer.message)
        }
    }

    /// Wire line answering a provider's question prompt (CodeBuddy question
    /// channel, Qoder elicitation form, Pi extension UI request).
    fn question_line(&self, answer: &QuestionAnswer<'_>) -> Option<String> {
        let _ = answer;
        None
    }

    /// Wire lines answering a provider's question prompt. Providers that need
    /// to send more than one frame override this; others use `question_line`.
    fn question_lines(&self, answer: &QuestionAnswer<'_>) -> Vec<String> {
        self.question_line(answer).into_iter().collect()
    }

    /// Wire line asking to interrupt the current turn.
    fn interrupt_line(&self, session_id: Option<&str>, turn_id: Option<&str>) -> Option<String>;

    /// How this provider accepts a message injected into a running turn.
    fn steer_mode(&self) -> SteerMode {
        SteerMode::Unsupported
    }

    /// Wire line injecting a user message into the running turn. `None` when
    /// the provider or current state cannot accept a steer.
    fn steer_line_with_attachments(
        &self,
        text: &str,
        attachments: &[InputAttachment],
        session_id: Option<&str>,
        turn_id: Option<&str>,
        model: Option<&ModelInfo>,
        effort: Option<&str>,
    ) -> Option<String> {
        let _ = (text, attachments, session_id, turn_id, model, effort);
        None
    }

    /// Wire line asking for the provider's model catalog. The adapter answers
    /// with [`AgentEvent::ModelsListed`]. Empty when the catalog arrives with
    /// session creation (ACP).
    fn models_request_line(&self) -> String;

    /// Wire line switching the session's model, when the provider has a live
    /// switch command. `None` when the model is carried by the next turn
    /// instead (Codex) or before the session id is known.
    fn set_model_line(&self, session_id: Option<&str>, model: &ModelInfo) -> Option<String>;

    /// Launch arguments selecting the session's model. Providers that do not
    /// keep the model across a process restart return them; the default
    /// (empty) leaves startup to [`Provider::set_model_line`].
    fn model_launch_args(&self, _model: &ModelInfo) -> Vec<String> {
        Vec::new()
    }

    /// Whether every live [`Provider::set_model_line`] is answered, in order,
    /// with [`AgentEvent::ModelSwitchSettled`].
    fn reports_model_switch(&self) -> bool {
        false
    }

    /// Whether a turn's reported [`crate::agent::events::Usage`] aggregates
    /// every model call in the turn (tool loops included). Such totals are
    /// right for session statistics but cannot stand in for the final context
    /// size, which must come from the last call or a transcript refresh.
    fn turn_usage_is_cumulative(&self) -> bool {
        false
    }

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

    /// Wire line switching the session permission mode for subsequent turns,
    /// as `(request_id, encoded_line)`. `config_id` is the live ACP mode config
    /// option id; `None` falls back to the provider's mode method.
    fn set_permission_mode_line(
        &self,
        _session_id: Option<&str>,
        _config_id: Option<&str>,
        _mode: PermissionMode,
    ) -> Option<(String, String)> {
        None
    }

    /// Whether the permission mode can be switched on a live process without
    /// a restart. Providers that also carry the mode in their launch arguments
    /// fall back to the next spawn when a live switch is refused.
    fn switches_permission_mode_live(&self) -> bool {
        false
    }

    /// Whether a live permission-mode write must wait for the provider's
    /// session handshake to produce a session id (ACP).
    fn defers_permission_mode_until_session(&self) -> bool {
        self.kind()
            .capabilities()
            .defers_permission_mode_until_session
    }

    /// Whether the reasoning effort is fixed by process launch arguments.
    fn effort_in_launch_args(&self) -> bool {
        self.kind().capabilities().effort_in_launch_args
    }

    /// Whether a live effort command must wait for the session handshake (ACP).
    fn defers_effort_until_session(&self) -> bool {
        self.kind().capabilities().defers_effort_until_session
    }

    /// Whether the effort option is tied to the active model, so a model
    /// switch invalidates the old options until the agent reports new ones.
    fn effort_tracks_model_config(&self) -> bool {
        self.kind().capabilities().effort_tracks_model_config
    }

    /// The effort choices known before the provider reports any.
    fn default_effort_state(&self) -> EffortState {
        EffortState::default()
    }

    /// Whether a selected model has to wait until the provider has created or
    /// loaded its session id (ACP).
    fn defers_model_until_session(&self) -> bool {
        self.kind().capabilities().defers_model_until_session
    }

    /// Whether a user prompt must wait until the provider's session handshake
    /// completed (`initialize` + `session/new|load` responded).
    fn defers_prompt_until_session_ready(&self) -> bool {
        self.kind().capabilities().defers_prompt_until_session_ready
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

    /// Wire line deleting a disposable session (catalog probes for providers
    /// that persist every `session/new`).
    fn dispose_session_line(&self, _session_id: &str) -> Option<String> {
        None
    }

    /// Whether catalog probes must wait for the session id and delete the
    /// session they created.
    fn disposes_probe_sessions(&self) -> bool {
        false
    }

    /// Extract a title from a one-shot command's raw stdout.
    fn parse_title_output(&self, output: &str) -> String {
        output.to_owned()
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
        ProviderKind::CommandCode => &super::commandcode::INSTANCE,
        ProviderKind::OpenCode => &super::opencode::INSTANCE,
        ProviderKind::Dsh => &super::dsh::INSTANCE,
        ProviderKind::Fx => &super::fx::INSTANCE,
    }
}

mod launch;
#[cfg(test)]
mod tests;

pub use launch::*;
