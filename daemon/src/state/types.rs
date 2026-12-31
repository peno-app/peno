//! Shared state data types: sessions, items, workspaces and preferences.

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use crate::compat::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent::events::{
    EffortOption, EffortState, ModelInfo, PermissionMode, PermissionOption, SlashCommand,
};
use crate::agent::provider::ProviderKind;
use crate::agent::reducer::{Item, ItemId, NoticeTone, ToolItem, TurnSummary};
use crate::i18n::tr;

use super::composer::{Attachment, ComposerDraft};
use super::git::GitCheckout;
use super::{SessionId, WorkspaceId};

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

/// A user message waiting for the active turn to finish.
#[derive(Debug, Clone, PartialEq)]
pub struct QueuedPrompt {
    pub id: u64,
    pub text: String,
    pub attachments: Vec<Attachment>,
}

impl QueuedPrompt {
    /// Plain-text summary for clients that render queued prompts as strings.
    pub fn display_text(&self) -> String {
        let text = self.text.trim();
        if !text.is_empty() {
            return text.to_owned();
        }
        let names: Vec<&str> = self
            .attachments
            .iter()
            .map(|attachment| attachment.name.as_str())
            .filter(|name| !name.is_empty())
            .collect();
        if names.is_empty() {
            tr("Attachment", "附件").to_owned()
        } else {
            names.join(", ")
        }
    }
}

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

/// Live timing of the turn being streamed.
#[derive(Debug, Default)]
pub(crate) struct TurnMetrics {
    pub(super) last_delta_at: Option<Instant>,
    pub(super) active_ms: f64,
    pub(super) streamed_chars: u64,
}

/// Metrics computed when a turn finishes.
pub(super) struct FinishedTurnMetrics {
    pub(super) output_tokens: u64,
    pub(super) generation_ms: u64,
    pub(super) speed_tps: Option<f64>,
}

/// Session-level metadata (read by the sidebar, header and composer).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionMeta {
    /// Pending and past model-switch dividers.
    pub model_log: super::model_log::ModelLog,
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

/// Item data used for rendering (one signal per item).
#[derive(Debug, Clone, PartialEq)]
pub enum ItemData {
    User {
        text: String,
        attachments: Vec<crate::agent::events::MessageAttachment>,
    },
    Assistant {
        text: String,
        streaming: bool,
    },
    Thinking {
        text: String,
        streaming: bool,
        /// Start time of a live streaming block, used to measure its duration.
        started_at: Option<Instant>,
        /// Elapsed time once the block finished (None for replayed history).
        duration_ms: Option<u64>,
    },
    Tool(ToolItem),
    Notice {
        text: String,
        tone: NoticeTone,
    },
    TurnResult(TurnSummary),
    ModelSwitch {
        from: String,
        to: String,
    },
}

/// Compact preview text for list rows, shared by persistence and mobile views.
pub fn item_preview(data: &ItemData) -> Option<String> {
    let text = match data {
        ItemData::User { text, attachments } if text.trim().is_empty() => {
            attachments.first()?.name.rsplit(['/', '\\']).next()?
        }
        ItemData::User { text, .. } | ItemData::Assistant { text, .. } => text,
        _ => return None,
    };
    peno_chat_presentation::message_preview(text)
}

impl ItemData {
    pub(super) fn from_item(item: Item) -> Self {
        match item {
            Item::User {
                text, attachments, ..
            } => ItemData::User { text, attachments },
            Item::Assistant {
                text, streaming, ..
            } => ItemData::Assistant { text, streaming },
            Item::Thinking {
                text, streaming, ..
            } => ItemData::Thinking {
                text,
                streaming,
                started_at: streaming.then(Instant::now),
                duration_ms: None,
            },
            Item::Tool { tool, .. } => ItemData::Tool(tool),
            Item::Notice { text, tone, .. } => ItemData::Notice { text, tone },
            Item::TurnResult { summary, .. } => ItemData::TurnResult(summary),
            Item::ModelSwitch { from, to, .. } => ItemData::ModelSwitch { from, to },
        }
    }
}

/// An image shown large in the full-window viewer.
#[derive(Debug, Clone, PartialEq)]
pub struct ImagePreview {
    pub src: String,
    pub alt: String,
}

/// One timeline entry: stable key, data signal and expanded state.
#[derive(Clone, Copy)]
pub struct ItemSlot {
    /// Stable key for this slot across the Store lifetime; group folds key on it.
    pub key: u64,
    /// Reducer-local item id (stable within this session's timeline).
    pub id: ItemId,
    pub data: Signal<ItemData>,
    /// Expanded state for a thinking block or tool card's own details.
    pub open: Signal<bool>,
    /// Reader's explicit open/closed choice for the process group this slot heads.
    /// `None` follows the group's live state (open while active, collapsed when settled).
    pub fold: Signal<Option<bool>>,
    /// When this step first appeared live; `None` for history replayed from disk.
    pub started_at: Option<Instant>,
    /// When this step finished streaming/running; `None` while active or in history.
    pub finished_at: Signal<Option<Instant>>,
    /// Wall-clock creation time (Unix milliseconds), when known.
    pub created_at_ms: Option<u64>,
}

impl ItemSlot {
    pub(crate) fn dispose(self) {
        self.data.dispose();
        self.open.dispose();
        self.fold.dispose();
        self.finished_at.dispose();
    }
}

impl PartialEq for ItemSlot {
    fn eq(&self, other: &Self) -> bool {
        self.data == other.data
    }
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

#[derive(Clone, Copy)]
pub struct SessionModel {
    pub id: SessionId,
    pub meta: Signal<SessionMeta>,
    /// Timeline items (each with its own `Signal<ItemData>`).
    pub items: Signal<Vec<ItemSlot>>,
    pub permission: Signal<Option<PendingPermission>>,
    /// Needs the user's attention (waiting for approval / turn finished while user is elsewhere).
    pub attention: Signal<bool>,
    /// Model catalog of the session's provider (empty until loaded).
    pub models: Signal<Vec<ModelInfo>>,
    /// Whether the provider answered the model catalog request.
    pub models_loaded: Signal<bool>,
    /// Permission modes available for this session (narrowed to what the
    /// agent advertises after the ACP handshake).
    pub permission_modes: Signal<Vec<PermissionMode>>,
    /// Per-session composer draft (text, caret and attachments).
    pub draft: Signal<ComposerDraft>,
    /// Slash commands advertised by the provider.
    pub slash_commands: Signal<Vec<SlashCommand>>,
    /// Token speed and usage statistics for this session.
    pub stats: Signal<SessionStats>,
    /// Reasoning/thinking effort choices and the active selection.
    pub effort: Signal<EffortState>,
    /// Last effective reasoning effort per model in this session, keyed by
    /// [`effort_map_key`]. Absent: no choice recorded yet; `Some(None)`: the
    /// model's default effort.
    pub effort_by_model: Signal<HashMap<String, Option<String>>>,
    /// Whether a manual title regeneration is in flight.
    pub title_pending: Signal<bool>,
    /// Whether the timeline currently shows live work (streaming text,
    /// streaming thinking, or a running tool) for the current turn.
    pub active_output: Signal<bool>,
    /// Prompts queued until the active turn finishes (shared by desktop and phone).
    pub queue: Signal<Vec<QueuedPrompt>>,
    /// The user stopped the active turn while prompts were queued.
    pub queue_paused: Signal<bool>,
}

impl SessionModel {
    pub(crate) fn dispose(self) {
        let slots = self.items.with_untracked(|slots| slots.clone());
        for slot in slots {
            slot.dispose();
        }
        self.meta.dispose();
        self.items.dispose();
        self.permission.dispose();
        self.attention.dispose();
        self.models.dispose();
        self.models_loaded.dispose();
        self.permission_modes.dispose();
        self.draft.dispose();
        self.slash_commands.dispose();
        self.stats.dispose();
        self.effort.dispose();
        self.effort_by_model.dispose();
        self.title_pending.dispose();
        self.active_output.dispose();
        self.queue.dispose();
        self.queue_paused.dispose();
    }
}

impl PartialEq for SessionModel {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

/// Key for a model within a session's per-model effort map. The provider keeps
/// models with the same id (for example Pi `provider/model`) distinct.
pub fn effort_map_key(kind: ProviderKind, model: &ModelInfo) -> String {
    format!("{}:{}", kind.as_str(), model.key())
}

#[derive(Clone, Copy)]
pub struct SessionEntry {
    pub id: SessionId,
    pub model: SessionModel,
}

/// A saved session being restored into a workspace.
#[derive(Debug, Clone)]
pub(crate) struct RestoredSession {
    pub model_log: super::model_log::ModelLog,
    pub(super) kind: ProviderKind,
    pub(super) id: String,
    pub(super) title: Option<String>,
    pub(super) title_source: TitleSource,
    pub(super) title_stage: TitleStage,
    pub(super) updated_at: u64,
    pub(super) model: Option<ModelInfo>,
    pub(super) effort: Option<String>,
    pub(super) efforts_by_model: HashMap<String, Option<String>>,
    pub(super) permission_mode: Option<String>,
    pub(super) context_tokens: Option<u64>,
    pub(super) context_window: Option<u64>,
    pub(super) pinned: bool,
    pub(super) archived: bool,
    pub(super) automation_id: Option<u64>,
    pub(super) bot_id: Option<u64>,
    pub(super) bot_home: bool,
    pub(super) preview: Option<String>,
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

impl PartialEq for WorkspaceModel {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl PartialEq for SessionEntry {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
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

#[derive(Clone, Copy)]
pub struct WorkspaceModel {
    pub id: WorkspaceId,
    pub path: Signal<SharedString>,
    /// Bot that owns this hidden home workspace, when it belongs to a bot.
    pub bot_owner: Option<u64>,
    pub sessions: Signal<Vec<SessionEntry>>,
    pub active: Signal<Option<SessionId>>,
    /// Current Git branch or detached commit (None outside a repo).
    pub git: Signal<Option<GitCheckout>>,
    /// Workspace icon (built-in, uploaded image, or discovered repository avatar).
    pub icon: Signal<WorkspaceIcon>,
    /// Content-addressed 64x64 PNG thumbnail for image icons.
    pub icon_thumb: Signal<Option<WorkspaceThumb>>,
    /// Custom display name; `None` shows the folder name.
    pub name: Signal<Option<SharedString>>,
    /// Whether the workspace's session list is collapsed.
    pub collapsed: Signal<bool>,
    /// Last selection made in this workspace, reused by its new sessions.
    pub last_selection: Signal<Option<SessionSelection>>,
}

impl WorkspaceModel {
    pub(crate) fn dispose(self) {
        self.path.dispose();
        self.sessions.dispose();
        self.active.dispose();
        self.git.dispose();
        self.icon.dispose();
        self.icon_thumb.dispose();
        self.name.dispose();
        self.collapsed.dispose();
        self.last_selection.dispose();
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_icon_persisted_values_round_trip() {
        assert_eq!(
            WorkspaceIcon::from_persisted(Some("builtin:rocket")),
            WorkspaceIcon::BuiltIn("rocket".into())
        );
        assert_eq!(
            WorkspaceIcon::from_persisted(Some("builtin:unknown")),
            WorkspaceIcon::None
        );
        assert_eq!(
            WorkspaceIcon::from_persisted(Some("file:/definitely/missing/icon.png")),
            WorkspaceIcon::None
        );
        assert_eq!(
            WorkspaceIcon::BuiltIn("star".into())
                .to_persisted()
                .as_deref(),
            Some("builtin:star")
        );
        assert_eq!(WorkspaceIcon::None.to_persisted(), None);
    }

    #[test]
    fn session_stats_average_speed_and_total_tokens() {
        let stats = SessionStats {
            turns: 2,
            input_tokens: 1_000,
            output_tokens: 300,
            cache_read_tokens: 200,
            cache_creation_tokens: 50,
            generation_ms: 3_000,
            last_output_tokens: Some(150),
            last_generation_ms: Some(1_500),
            last_speed_tps: Some(100.0),
            peak_speed_tps: Some(120.0),
            ..Default::default()
        };
        assert_eq!(stats.total_tokens(), 1_550);
        assert!((stats.average_speed_tps().unwrap() - 100.0).abs() < 1e-9);
        assert_eq!(SessionStats::default().average_speed_tps(), None);
    }
}
