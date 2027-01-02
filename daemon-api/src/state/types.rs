//! Serializable state DTOs shared by the daemon and its local clients.

use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent::events::{EffortOption, ModelInfo, PermissionMode, PermissionOption};
use crate::agent::provider::ProviderKind;
use crate::state::composer::Attachment;
use crate::state::model_log::ModelLog;

/// What Enter/Submit does while the agent is already working on a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FollowUpBehavior {
    /// Hold the message and send it after the active turn finishes.
    #[default]
    Queue,
    /// Inject the message into the active turn when the provider supports it.
    Steer,
}

impl FollowUpBehavior {
    pub fn as_str(self) -> &'static str {
        match self {
            FollowUpBehavior::Queue => "queue",
            FollowUpBehavior::Steer => "steer",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "queue" => Some(FollowUpBehavior::Queue),
            "steer" => Some(FollowUpBehavior::Steer),
            _ => None,
        }
    }
}

/// How a composer submission should be delivered when a turn is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendMode {
    /// Follow the global follow-up behavior setting.
    #[default]
    Auto,
    /// Always queue for the next turn.
    Queue,
    /// Try to steer the running turn, falling back to the queue.
    Steer,
}

impl SendMode {
    pub fn as_str(self) -> &'static str {
        match self {
            SendMode::Auto => "auto",
            SendMode::Queue => "queue",
            SendMode::Steer => "steer",
        }
    }
}

/// Why an explicit steer request fell back to queueing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FallbackReason {
    SteerUnsupported,
    WaitingPermission,
    SteerPending,
    SlashCommand,
    SteerRefused,
}

/// Result of submitting a composer draft.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum SendOutcome {
    Sent,
    Queued { id: u64 },
    QueuedFallback { id: u64, reason: FallbackReason },
    Steered,
    Handled,
    QueueFull,
    Rejected { reason: String },
}

impl SendOutcome {
    /// Whether the draft was consumed and should be cleared from the composer.
    pub fn consumed(&self) -> bool {
        matches!(
            self,
            SendOutcome::Sent
                | SendOutcome::Queued { .. }
                | SendOutcome::QueuedFallback { .. }
                | SendOutcome::Steered
                | SendOutcome::Handled
        )
    }
}

/// Full draft returned when a queued message is withdrawn for editing.
/// Full draft returned when a queued message is withdrawn for editing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueuedDraft {
    pub text: String,
    pub attachments: Vec<Attachment>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Idle,
    Running,
    WaitingPermission,
}

/// Where a session's displayed title came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TitleSource {
    /// Still the default title (no message sent yet).
    #[default]
    Default,
    /// Derived automatically from the conversation.
    Auto,
    /// Renamed by the user.
    User,
}

impl TitleSource {
    pub fn as_str(self) -> &'static str {
        match self {
            TitleSource::Default => "default",
            TitleSource::Auto => "auto",
            TitleSource::User => "user",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "auto" => Some(TitleSource::Auto),
            "user" => Some(TitleSource::User),
            _ => None,
        }
    }
}

/// How far automatic title generation has progressed for a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TitleStage {
    /// Heuristic seed title from the first message.
    #[default]
    Seed,
    /// Final title (user rename, or a future automatic refinement).
    Refined,
}

impl TitleStage {
    pub fn as_str(self) -> &'static str {
        match self {
            TitleStage::Seed => "seed",
            TitleStage::Refined => "refined",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "seed" => Some(TitleStage::Seed),
            "refined" => Some(TitleStage::Refined),
            _ => None,
        }
    }
}

/// One known agent provider and its local detection / enable state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AgentStatus {
    pub kind: ProviderKind,
    /// Whether the provider's CLI executable was found on this machine.
    pub installed: bool,
    /// Absolute path of the detected executable, when installed.
    pub path: Option<String>,
    /// User preference from Settings; disabled agents are not selectable.
    pub enabled: bool,
    /// Version reported by `<cli> --version`, when it could be read.
    pub version: Option<String>,
}

impl AgentStatus {
    pub fn selectable(&self) -> bool {
        self.installed && self.enabled
    }
}

/// Model catalog shared by Settings and sessions, per provider.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentModelCatalog {
    pub models: Vec<ModelInfo>,
    /// Provider/model effort options reported alongside the catalog (ACP).
    pub efforts: Vec<EffortOption>,
    /// ACP configOptions id that owns the effort select.
    pub effort_config_id: Option<String>,
    /// Provider-reported selected effort when the catalog was listed.
    pub effort_selected: Option<String>,
    /// Whether the provider offers a Default (provider/model default) choice.
    pub effort_allow_default: bool,
    /// Per-model effort choices for providers whose effort config follows the
    /// active model, keyed by `ModelInfo::key`; `None` while probing.
    pub model_efforts: HashMap<String, Option<Vec<EffortOption>>>,
    /// Whether `models` holds a known listing (probe, live session or disk).
    pub loaded: bool,
    /// A catalog probe is in flight.
    pub loading: bool,
    /// When the listing was last confirmed by a probe or live session.
    pub fetched_at: Option<u64>,
    /// Launch/binary stamp the listing was observed under.
    pub input_stamp: Option<String>,
    /// CLI version the listing was observed under, when known.
    pub cli_version: Option<String>,
    /// When the last probe failed without producing a listing.
    pub failed_at: Option<u64>,
    /// When any probe was last attempted (success, failure, or empty result).
    #[serde(default)]
    pub last_attempt_at: Option<u64>,
    /// Human-readable reason the last probe failed, when it did.
    #[serde(default)]
    pub last_error: Option<String>,
    /// Consecutive failed/empty probes since the last successful listing.
    #[serde(default)]
    pub consecutive_failures: u32,
    /// Earliest time the next probe may run after failure backoff.
    #[serde(default)]
    pub next_retry_at: Option<u64>,
    /// Monotonic generation used to discard stale probe results.
    #[serde(default)]
    pub probe_generation: u64,
}

/// Where a session's model catalog came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatalogSource {
    #[default]
    None,
    /// Seeded from the shared provider catalog.
    Shared,
    /// Listed by the session's own provider process.
    Live,
}

/// Token speed and usage statistics for one session (resets when the app restarts).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionStats {
    pub turns: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_creation_tokens: u64,
    /// Active generation time across completed turns, in milliseconds
    /// (pauses for tools and approvals are left out).
    pub generation_ms: u64,
    pub last_output_tokens: Option<u64>,
    pub last_generation_ms: Option<u64>,
    pub last_speed_tps: Option<f64>,
    pub peak_speed_tps: Option<f64>,
    /// Current turn while streaming: estimated output tokens so far.
    pub live_output_tokens: Option<u64>,
    /// Current turn while streaming: active generation time so far.
    pub live_active_ms: Option<u64>,
    /// Current turn while streaming: estimated output speed.
    pub live_speed_tps: Option<f64>,
}

impl SessionStats {
    /// Average generation speed across completed turns (output tokens per second).
    pub fn average_speed_tps(&self) -> Option<f64> {
        (self.generation_ms > 0 && self.output_tokens > 0)
            .then_some(self.output_tokens as f64 / (self.generation_ms as f64 / 1000.0))
    }

    /// All tokens billed/tracked for the session (input, output, cache).
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens
            .saturating_add(self.output_tokens)
            .saturating_add(self.cache_read_tokens)
            .saturating_add(self.cache_creation_tokens)
    }
}

/// Session-level metadata (read by the sidebar, header and composer).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionMeta {
    /// Pending and past model-switch dividers.
    pub model_log: ModelLog,
    pub title: String,
    /// Where the displayed title came from (guards history reload and renaming).
    pub title_source: TitleSource,
    /// Current automatic-title stage.
    pub title_stage: TitleStage,
    pub status: SessionStatus,
    pub provider: ProviderKind,
    pub session_id: Option<String>,
    /// Whether the first message was sent; the agent is locked after that.
    pub started: bool,
    /// Ephemeral "new session" draft: kept in memory only, reused by new-session
    /// actions and cleared from `state.json` until the first message is sent.
    pub draft: bool,
    /// Current or selected model (None: provider default).
    pub model: Option<ModelInfo>,
    /// Selected permission mode (normalized to the provider's supported modes).
    pub permission_mode: PermissionMode,
    pub cost_usd: Option<f64>,
    /// Context size of the latest turn, when the provider reports usage.
    pub context_tokens: Option<u64>,
    /// Context window of the current model, when known.
    pub context_window: Option<u64>,
    /// Fraction of the context window used, when the provider reports only
    /// a ratio (Qoder history without a known window).
    pub context_ratio: Option<f64>,
    /// Last activity time (Unix milliseconds) for the sidebar's relative time.
    pub updated_at: u64,
    /// Pinned to the top of session lists.
    pub pinned: bool,
    /// Hidden from active session lists.
    pub archived: bool,
    /// Automation that created this session, when it was started by one.
    pub automation_id: Option<u64>,
    /// Bot this session belongs to, when it is a bot chat.
    pub bot_id: Option<u64>,
    /// Whether this is the bot's Home chat (otherwise an extra bot chat).
    pub bot_home: bool,
    /// Cached one-line preview of the latest user/assistant message, persisted
    /// so phone session lists do not have to parse whole transcripts.
    pub last_message_preview: Option<String>,
}

/// Whether a pending prompt is a tool approval or a multiple-choice question.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionKind {
    #[default]
    Approval,
    Question,
}

/// A pending permission request or question prompt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PendingPermission {
    pub request_id: String,
    /// Raw JSON-RPC id for providers that need it echoed back (Codex/ACP).
    pub raw_id: Option<Value>,
    pub tool_name: String,
    pub summary: String,
    pub input: Value,
    pub tool_use_id: Option<String>,
    /// Options offered by the provider (ACP) or choices for a question.
    pub options: Vec<PermissionOption>,
    /// Provider-suggested permission updates applied on "allow for session".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permission_suggestions: Vec<Value>,
    /// Whether this prompt is an approval or a question.
    #[serde(default)]
    pub kind: PermissionKind,
    /// Whether a question accepts multiple selected options.
    #[serde(default)]
    pub multi_select: bool,
    /// Optional short heading above a question.
    #[serde(default)]
    pub header: Option<String>,
    /// Zero-based index of the current question in a multi-question batch.
    #[serde(default)]
    pub question_index: usize,
    /// Number of questions in the batch; 0 when not a question prompt.
    #[serde(default)]
    pub question_total: usize,
}

/// Key for a model within a session's per-model effort map. The provider keeps
/// models with the same id (for example Pi `provider/model`) distinct.
pub fn effort_map_key(kind: ProviderKind, model: &ModelInfo) -> String {
    format!("{}:{}", kind.as_str(), model.key())
}

/// A remembered agent/model/effort/permission choice that seeds new sessions.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionSelection {
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelInfo>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<String>,
}

/// The icons a workspace can use.
pub const BUILTIN_WORKSPACE_ICONS: &[&str] = &[
    "folder", "terminal", "rocket", "star", "bolt", "book", "cube", "heart",
];

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WorkspaceIcon {
    #[default]
    None,
    /// One of [`BUILTIN_WORKSPACE_ICONS`].
    BuiltIn(String),
    /// A local image file (path under the app data directory, or a cached
    /// avatar fetched from the repository).
    Image(String),
}

impl WorkspaceIcon {
    pub fn to_persisted(&self) -> Option<String> {
        match self {
            WorkspaceIcon::None => None,
            WorkspaceIcon::BuiltIn(id) => Some(format!("builtin:{id}")),
            WorkspaceIcon::Image(path) => Some(format!("file:{path}")),
        }
    }

    pub fn from_persisted(value: Option<&str>) -> Self {
        let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
            return WorkspaceIcon::None;
        };
        if let Some(id) = value.strip_prefix("builtin:")
            && BUILTIN_WORKSPACE_ICONS.contains(&id)
        {
            return WorkspaceIcon::BuiltIn(id.to_owned());
        }
        if let Some(path) = value.strip_prefix("file:")
            && !path.is_empty()
            && Path::new(path).is_file()
        {
            return WorkspaceIcon::Image(path.to_owned());
        }
        WorkspaceIcon::None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceThumb {
    pub hash: String,
    pub path: String,
}

/// A message queued until the provider's session is ready.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueuedPromptSnapshot {
    pub id: u64,
    pub text: String,
    pub attachments: Vec<crate::agent::events::MessageAttachment>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Appearance,
    Agents,
    MobileTest,
    Advanced,
    About,
}

/// Appearance preference chosen in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    System,
    Light,
    Dark,
}

impl ThemePreference {
    pub fn as_str(self) -> &'static str {
        match self {
            ThemePreference::System => "system",
            ThemePreference::Light => "light",
            ThemePreference::Dark => "dark",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "system" => Some(ThemePreference::System),
            "light" => Some(ThemePreference::Light),
            "dark" => Some(ThemePreference::Dark),
            _ => None,
        }
    }
}

/// The user's choice for a permission request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PermissionDecision {
    AllowOnce,
    AllowAlways,
    Deny,
    /// Selected option ids for a question prompt.
    Select(Vec<String>),
}
