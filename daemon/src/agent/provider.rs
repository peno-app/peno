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

/// User-provided launch overrides for one provider: a command (program plus
/// literal prefix arguments), extra literal arguments, environment variables
/// and an optional default thinking level. Empty fields keep the provider's
/// stock launch.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchConfig {
    pub command: String,
    pub arguments: String,
    pub env: String,
    pub effort: String,
}

impl LaunchConfig {
    pub fn has_command(&self) -> bool {
        !self.command.trim().is_empty()
    }

    pub fn is_configured(&self) -> bool {
        self.has_command()
            || !self.arguments.trim().is_empty()
            || !self.env.trim().is_empty()
            || !self.effort.trim().is_empty()
    }

    pub fn env_pairs(&self) -> Vec<(String, String)> {
        parse_env_lines(&self.env)
    }
}

/// Program and literal arguments parsed from a launch command override.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchCommand {
    pub program: String,
    pub prefix_args: Vec<String>,
}

/// Parse a launch command without invoking a shell. Quotes group tokens;
/// shell operators and expansions are rejected so the value is only a program
/// and literal arguments.
pub fn parse_launch_command(input: &str) -> Option<LaunchCommand> {
    let tokens = tokenize_command(input)?;
    let (program, prefix_args) = tokens.split_first()?;
    if program.trim().is_empty() {
        return None;
    }
    Some(LaunchCommand {
        program: program.clone(),
        prefix_args: prefix_args.to_vec(),
    })
}

/// Parse extra literal launch arguments without invoking a shell.
pub fn parse_launch_arguments(input: &str) -> Option<Vec<String>> {
    if input.trim().is_empty() {
        return Some(Vec::new());
    }
    tokenize_command(input)
}

fn tokenize_command(input: &str) -> Option<Vec<String>> {
    const FORBIDDEN: &[char] = &[
        '$', '`', ';', '|', '&', '>', '<', '(', ')', '{', '}', '\n', '\r', '\0',
    ];
    let mut tokens = Vec::new();
    let mut token = String::new();
    let mut quote: Option<char> = None;
    let mut has_token = false;
    let mut escaped = false;
    for ch in input.chars() {
        if escaped {
            if ch == '\n' || ch == '\0' {
                return None;
            }
            token.push(ch);
            has_token = true;
            escaped = false;
            continue;
        }
        if let Some(active) = quote {
            if ch == active {
                quote = None;
            } else if !cfg!(windows) && ch == '\\' && active == '"' {
                escaped = true;
            } else if FORBIDDEN.contains(&ch) && active == '"' && matches!(ch, '$' | '`') {
                return None;
            } else {
                token.push(ch);
            }
            continue;
        }
        match ch {
            '\\' if !cfg!(windows) => escaped = true,
            '\'' | '"' => {
                quote = Some(ch);
                has_token = true;
            }
            ch if ch.is_whitespace() => {
                if has_token {
                    tokens.push(std::mem::take(&mut token));
                    has_token = false;
                }
            }
            ch if FORBIDDEN.contains(&ch) => return None,
            ch => {
                token.push(ch);
                has_token = true;
            }
        }
    }
    if escaped || quote.is_some() {
        return None;
    }
    if has_token {
        tokens.push(token);
    }
    Some(tokens)
}

/// Parse `KEY=VALUE` entries. Multi-line input uses one entry per line with
/// blank lines and `#` comments ignored; single-line input accepts
/// whitespace-separated entries with quoted values.
pub fn parse_env_lines(input: &str) -> Vec<(String, String)> {
    if !input.contains('\n') {
        let trimmed = input.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            return Vec::new();
        }
        if let Some(tokens) = tokenize_command(trimmed) {
            return tokens
                .into_iter()
                .filter_map(|token| parse_env_pair(&token))
                .collect();
        }
    }
    input
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            parse_env_pair(line)
        })
        .collect()
}

fn parse_env_pair(token: &str) -> Option<(String, String)> {
    let (key, value) = token.split_once('=')?;
    let key = key.trim();
    if key.is_empty() || key.chars().any(char::is_whitespace) {
        return None;
    }
    let value = value.trim();
    let value = value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .or_else(|| {
            value
                .strip_prefix('\'')
                .and_then(|rest| rest.strip_suffix('\''))
        })
        .unwrap_or(value);
    Some((key.to_owned(), value.to_owned()))
}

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

    /// Permission mode for new sessions unless the user picks another.
    fn default_permission_mode(&self) -> PermissionMode {
        PermissionMode::Ask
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

/// Concrete process launch after applying user overrides over the provider's
/// stock program, arguments and fallback environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchSpec {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub env_unset: Vec<String>,
}

fn env_key_unset(key: &str, unset: &[String]) -> bool {
    unset
        .iter()
        .any(|name| name == key || (cfg!(windows) && name.eq_ignore_ascii_case(key)))
}

pub fn resolve_launch(
    provider: &dyn Provider,
    launch: &LaunchConfig,
    detected_program: Option<String>,
    resume: Option<&str>,
    effort: Option<&str>,
    permission_mode: PermissionMode,
    proxy: Option<&ProxyConfig>,
) -> LaunchSpec {
    let command = parse_launch_command(&launch.command);
    let program = command
        .as_ref()
        .map(|command| command.program.clone())
        .or(detected_program)
        .unwrap_or_else(|| provider.program());
    let mut args = command
        .map(|command| command.prefix_args)
        .unwrap_or_default();
    args.extend(provider.launch_args_for(resume, effort, permission_mode, launch));
    let mut extra = parse_launch_arguments(&launch.arguments).unwrap_or_default();
    if provider.kind() == ProviderKind::OpenCode {
        // OpenCode 2's terminal command carries `--standalone`, which `acp` refuses.
        extra.retain(|arg| arg != "--standalone");
    }
    args.extend(extra);
    let mut env = provider.launch_env_for(launch);
    if let Some(proxy) = proxy {
        for (key, value) in proxy.env_pairs() {
            env.retain(|(existing, _)| existing != &key);
            env.push((key, value));
        }
    }
    let env_unset = provider.launch_env_unset();
    env.retain(|(key, _)| !env_key_unset(key, &env_unset));
    for (key, value) in launch.env_pairs() {
        if env_key_unset(&key, &env_unset) {
            continue;
        }
        env.retain(|(existing, _)| existing != &key);
        env.push((key, value));
    }
    LaunchSpec {
        program,
        args,
        env,
        env_unset,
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
    fn provider_catalog_matches_bundled_icons() {
        let kinds: Vec<&str> = ALL_PROVIDERS.iter().map(|kind| kind.as_str()).collect();
        assert_eq!(kinds, peno_provider_icons::PROVIDER_IDS);
        for kind in ALL_PROVIDERS {
            assert!(peno_provider_icons::svg(kind.as_str()).is_some());
            assert_eq!(ProviderKind::from_name(kind.as_str()), Some(*kind));
        }
    }

    fn capability_flags(kind: ProviderKind) -> [bool; 8] {
        let caps = kind.capabilities();
        [
            caps.reports_effort_with_models,
            caps.permission_mode_at_start,
            caps.defers_permission_mode_until_session,
            caps.effort_in_launch_args,
            caps.defers_effort_until_session,
            caps.effort_tracks_model_config,
            caps.defers_model_until_session,
            caps.defers_prompt_until_session_ready,
        ]
    }

    #[test]
    fn provider_capabilities_match_expected_matrix() {
        let expected = [
            (
                ProviderKind::Claude,
                [false, true, false, true, false, false, false, false],
            ),
            (
                ProviderKind::Pi,
                [false, false, false, false, false, false, false, false],
            ),
            (
                ProviderKind::Codex,
                [false, true, false, false, false, false, false, false],
            ),
            (
                ProviderKind::Qoder,
                [true, false, true, false, true, true, true, true],
            ),
            (
                ProviderKind::CodeBuddy,
                [true, false, true, false, true, true, true, true],
            ),
            (
                ProviderKind::Antigravity,
                [true, false, true, false, true, false, true, true],
            ),
            (
                ProviderKind::CommandCode,
                [true, false, true, false, true, true, true, true],
            ),
            (
                ProviderKind::OpenCode,
                [true, false, true, false, true, true, true, true],
            ),
            (
                ProviderKind::Dsh,
                [true, false, true, false, true, true, true, true],
            ),
            (
                ProviderKind::Fx,
                [true, false, true, false, true, true, true, true],
            ),
        ];
        for (kind, flags) in expected {
            assert_eq!(capability_flags(kind), flags, "{kind:?}");
        }
    }

    #[test]
    fn provider_instances_follow_the_capability_table() {
        for &kind in ALL_PROVIDERS {
            let prov = provider(kind);
            let actual = [
                prov.reports_effort_with_models(),
                prov.permission_mode_at_start(),
                prov.defers_permission_mode_until_session(),
                prov.effort_in_launch_args(),
                prov.defers_effort_until_session(),
                prov.effort_tracks_model_config(),
                prov.defers_model_until_session(),
                prov.defers_prompt_until_session_ready(),
            ];
            assert_eq!(actual, capability_flags(kind), "{kind:?}");
        }
    }

    #[test]
    fn base64_encodes_padded_and_unpadded_inputs() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"hello world"), "aGVsbG8gd29ybGQ=");
    }

    struct NoopAdapter;

    impl SessionAdapter for NoopAdapter {
        fn parse_line(&mut self, _line: &str) -> Vec<AgentEvent> {
            Vec::new()
        }
    }

    struct StubProvider;

    impl Provider for StubProvider {
        fn kind(&self) -> ProviderKind {
            ProviderKind::Claude
        }

        fn program(&self) -> String {
            "stub-cli".to_owned()
        }

        fn launch_env(&self) -> Vec<(String, String)> {
            vec![
                ("SHARED".to_owned(), "fallback".to_owned()),
                ("ONLY".to_owned(), "fallback".to_owned()),
            ]
        }

        fn launch_args(
            &self,
            resume: Option<&str>,
            effort: Option<&str>,
            _permission_mode: PermissionMode,
        ) -> Vec<String> {
            let mut args = Vec::new();
            if let Some(resume) = resume {
                args.extend(["--resume".to_owned(), resume.to_owned()]);
            }
            if let Some(effort) = effort {
                args.extend(["--effort".to_owned(), effort.to_owned()]);
            }
            args
        }

        fn permission_modes(&self) -> &'static [PermissionMode] {
            &[]
        }

        fn adapter(&self, _resume: Option<&str>) -> Box<dyn SessionAdapter> {
            Box::new(NoopAdapter)
        }

        fn user_message_line(
            &self,
            _text: &str,
            _session_id: Option<&str>,
            _model: Option<&ModelInfo>,
            _effort: Option<&str>,
        ) -> Option<String> {
            None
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

        fn interrupt_line(
            &self,
            _session_id: Option<&str>,
            _turn_id: Option<&str>,
        ) -> Option<String> {
            None
        }

        fn models_request_line(&self) -> String {
            String::new()
        }

        fn set_model_line(&self, _session_id: Option<&str>, _model: &ModelInfo) -> Option<String> {
            None
        }

        fn list_sessions(&self, _cwd: &Path) -> Vec<String> {
            Vec::new()
        }

        fn load_history(&self, _cwd: &Path, _session_id: &str) -> Option<LoadedHistory> {
            None
        }
    }

    #[test]
    fn launch_command_parses_quotes_and_rejects_shell_syntax() {
        let parsed =
            parse_launch_command(r#"/opt/my wrapper --profile "work mode" --flag='a b'"#).unwrap();
        assert_eq!(parsed.program, "/opt/my");
        assert_eq!(
            parsed.prefix_args,
            vec!["wrapper", "--profile", "work mode", "--flag=a b"]
        );
        assert!(parse_launch_command("   ").is_none());
        assert!(parse_launch_command("wrapper; rm -rf /").is_none());
        assert!(parse_launch_command("wrapper $(whoami)").is_none());
        assert!(parse_launch_command("wrapper `id`").is_none());
        assert!(parse_launch_command("wrapper | cat").is_none());
        assert!(parse_launch_command("wrapper 'unterminated").is_none());
    }

    #[cfg(windows)]
    #[test]
    fn launch_command_preserves_windows_paths() {
        let parsed =
            parse_launch_command(r#""C:\Program Files\agent.cmd" C:\data\profile"#).unwrap();
        assert_eq!(parsed.program, r"C:\Program Files\agent.cmd");
        assert_eq!(parsed.prefix_args, [r"C:\data\profile"]);
    }

    #[test]
    fn env_lines_parse_values_and_skip_comments() {
        let pairs = parse_env_lines(
            "# comment\n\nA=1\nB = two words \nC=\"quoted value\"\nD='single'\nINVALID\nE=\n",
        );
        assert_eq!(
            pairs,
            vec![
                ("A".to_owned(), "1".to_owned()),
                ("B".to_owned(), "two words".to_owned()),
                ("C".to_owned(), "quoted value".to_owned()),
                ("D".to_owned(), "single".to_owned()),
                ("E".to_owned(), String::new()),
            ]
        );
        assert_eq!(
            parse_env_lines("A=1 B=\"two words\" C='three words'"),
            vec![
                ("A".to_owned(), "1".to_owned()),
                ("B".to_owned(), "two words".to_owned()),
                ("C".to_owned(), "three words".to_owned()),
            ]
        );
        assert!(parse_env_lines("# only a comment").is_empty());
    }

    #[test]
    fn resolve_launch_applies_command_and_env_overrides() {
        let provider = StubProvider;
        let base = resolve_launch(
            &provider,
            &LaunchConfig::default(),
            Some("/usr/local/bin/stub".to_owned()),
            Some("sid-1"),
            Some("high"),
            PermissionMode::Ask,
            None,
        );
        assert_eq!(base.program, "/usr/local/bin/stub");
        assert_eq!(base.args, vec!["--resume", "sid-1", "--effort", "high"]);
        assert_eq!(
            base.env,
            vec![
                ("SHARED".to_owned(), "fallback".to_owned()),
                ("ONLY".to_owned(), "fallback".to_owned()),
            ]
        );

        let launch = LaunchConfig {
            command: r#"/tmp/wrapper --profile "work mode""#.to_owned(),
            arguments: r#"--extra "two words""#.to_owned(),
            env: "# gateway\nSHARED=override\nEXTRA='two words'\n".to_owned(),
            effort: "high".to_owned(),
        };
        let resolved = resolve_launch(
            &provider,
            &launch,
            Some("/usr/local/bin/stub".to_owned()),
            Some("sid-2"),
            None,
            PermissionMode::Ask,
            None,
        );
        assert_eq!(resolved.program, "/tmp/wrapper");
        assert_eq!(
            resolved.args,
            vec![
                "--profile",
                "work mode",
                "--resume",
                "sid-2",
                "--extra",
                "two words"
            ]
        );
        assert_eq!(
            resolved.env,
            vec![
                ("ONLY".to_owned(), "fallback".to_owned()),
                ("SHARED".to_owned(), "override".to_owned()),
                ("EXTRA".to_owned(), "two words".to_owned()),
            ]
        );

        let invalid = LaunchConfig {
            command: "wrapper | cat".to_owned(),
            arguments: String::new(),
            env: "SHARED=override".to_owned(),
            effort: String::new(),
        };
        let fallback = resolve_launch(
            &provider,
            &invalid,
            None,
            None,
            None,
            PermissionMode::Ask,
            None,
        );
        assert_eq!(fallback.program, "stub-cli");
        assert_eq!(
            fallback.env,
            vec![
                ("ONLY".to_owned(), "fallback".to_owned()),
                ("SHARED".to_owned(), "override".to_owned()),
            ]
        );
    }

    #[test]
    fn resolve_launch_injects_configured_proxy_env_before_launch_overrides() {
        let provider = StubProvider;
        let proxy = crate::proxy::ProxyConfig::from_settings("http://127.0.0.1:7890", "*.internal")
            .expect("proxy config");
        let base = resolve_launch(
            &provider,
            &LaunchConfig::default(),
            Some("/usr/local/bin/stub".to_owned()),
            None,
            None,
            PermissionMode::Ask,
            Some(&proxy),
        );
        let value = |env: &[(String, String)], key: &str| -> Option<String> {
            env.iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
        };
        for key in [
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "ALL_PROXY",
            "http_proxy",
            "https_proxy",
            "all_proxy",
        ] {
            assert_eq!(
                value(&base.env, key).as_deref(),
                Some("http://127.0.0.1:7890"),
                "{key}"
            );
        }
        for key in ["NO_PROXY", "no_proxy"] {
            assert_eq!(
                value(&base.env, key).as_deref(),
                Some("localhost,127.0.0.1,::1,*.internal"),
                "{key}"
            );
        }

        let launch = LaunchConfig {
            env: "HTTPS_PROXY=http://override.local:9".to_owned(),
            ..LaunchConfig::default()
        };
        let overridden = resolve_launch(
            &provider,
            &launch,
            None,
            None,
            None,
            PermissionMode::Ask,
            Some(&proxy),
        );
        assert_eq!(
            value(&overridden.env, "HTTPS_PROXY").as_deref(),
            Some("http://override.local:9")
        );
        assert_eq!(
            value(&overridden.env, "HTTP_PROXY").as_deref(),
            Some("http://127.0.0.1:7890")
        );
    }

    #[test]
    fn model_catalog_policy_differs_for_dynamic_providers() {
        assert_eq!(
            ProviderKind::Pi.model_catalog_ttl_ms(),
            15 * 60 * 1000,
            "Pi lists can change through models.json/extensions"
        );
        assert_eq!(ProviderKind::Codex.model_catalog_ttl_ms(), 15 * 60 * 1000);
        assert_eq!(
            ProviderKind::OpenCode.model_catalog_ttl_ms(),
            15 * 60 * 1000
        );
        assert_eq!(
            ProviderKind::Claude.model_catalog_ttl_ms(),
            6 * 60 * 60 * 1000
        );
    }

    #[test]
    fn model_catalog_failure_delay_backs_off_and_caps() {
        assert_eq!(ProviderKind::Claude.catalog_failure_delay_ms(1), 30 * 1000);
        assert_eq!(ProviderKind::Claude.catalog_failure_delay_ms(2), 60 * 1000);
        assert_eq!(ProviderKind::Claude.catalog_failure_delay_ms(3), 120 * 1000);
        assert_eq!(
            ProviderKind::Claude.catalog_failure_delay_ms(10),
            15 * 60 * 1000,
            "failure backoff caps at 15 minutes"
        );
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
