//! Reactive app state and session runtime.
//!
//! - Structure (workspaces, session lists, item lists) lives in signals the UI binds to;
//! - Each timeline item owns a `Signal<ItemData>`: streaming text updates only that
//!   signal and never touches other rows;
//! - Non-reactive data (process handles, reducers, pending approvals) lives in `Stored`
//!   and is only accessed on the engine thread.
//!
//! This module owns the shared state types and `Store` construction; behavior is
//! split across `settings`, `workspaces`, `sessions`, `titles`, `chat` and `events`.

pub mod persist;
mod helpers;
mod workspaces;
mod sessions;
mod titles;
mod chat;
mod events;
mod settings;

pub mod composer;
mod git;
pub(crate) mod mobile;
pub use composer::{Attachment, ComposerDraft};
pub use git::GitCheckout;
pub use helpers::{permission_summary, tool_input_summary};
use helpers::truncate_chars;
use settings::detect_agent_statuses;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use nsh_core::element::desktop::window_state;
use nsh_core::file_dialog::OpenDialog;
use nsh_core::notifications::Notification;
use nsh_core::{DialogButton, DialogButtonStyle};
use nsh_core::prelude::*;
use serde_json::Value;

use crate::agent::detect;
use crate::agent::events::{
    AgentEvent, EffortOption, EffortState, InputAttachment, MessageAttachment, ModelInfo,
    PermissionMode, PermissionOption, SlashCommand, TurnFinished,
};
use crate::agent::provider::{
    self, ALL_PROVIDERS, DEFAULT_PROVIDER, LaunchConfig, LoadedHistory, Provider, ProviderKind,
};
use crate::agent::reducer::{Change, Item, ItemId, NoticeTone, Reducer, ToolItem, ToolStatus, TurnSummary};
use crate::agent::title::{seed_title, TITLE_MAX_CHARS};
use crate::agent::runtime::{ChildHandle, RuntimeEvent, spawn_process};
use crate::i18n::{LanguagePreference, apply_language, tr};

pub type SessionId = u64;
pub type WorkspaceId = u64;

pub const DEFAULT_SIDEBAR_WIDTH: f32 = 296.0;
pub const MIN_SIDEBAR_WIDTH: f32 = 220.0;
pub const MAX_SIDEBAR_WIDTH: f32 = 520.0;

pub fn clamp_sidebar_width(width: f32) -> f32 {
    if width.is_finite() {
        width.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH)
    } else {
        DEFAULT_SIDEBAR_WIDTH
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionStatus {
    Idle,
    Running,
    WaitingPermission,
}

/// Where a session's displayed title came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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
#[derive(Debug, Clone, PartialEq)]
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
#[derive(Debug, Clone, Default, PartialEq)]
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
}

/// Where a session's model catalog came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CatalogSource {
    #[default]
    None,
    /// Seeded from the shared provider catalog.
    Shared,
    /// Listed by the session's own provider process.
    Live,
}

/// Token speed and usage statistics for one session (resets when the app restarts).
#[derive(Debug, Clone, Default, PartialEq)]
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
        (self.generation_ms > 0 && self.output_tokens > 0).then(|| {
            self.output_tokens as f64 / (self.generation_ms as f64 / 1000.0)
        })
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
    last_delta_at: Option<Instant>,
    active_ms: f64,
    streamed_chars: u64,
}

/// Metrics computed when a turn finishes.
struct FinishedTurnMetrics {
    output_tokens: u64,
    generation_ms: u64,
    speed_tps: Option<f64>,
}

/// Session-level metadata (read by the sidebar, header and composer).
#[derive(Debug, Clone, PartialEq)]
pub struct SessionMeta {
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
}

/// Item data used for rendering (one signal per item).
#[derive(Debug, Clone, PartialEq)]
pub enum ItemData {
    User {
        text: String,
        attachments: Vec<crate::agent::events::MessageAttachment>,
    },
    Assistant { text: String, streaming: bool },
    Thinking {
        text: String,
        streaming: bool,
        /// Start time of a live streaming block, used to measure its duration.
        started_at: Option<Instant>,
        /// Elapsed time once the block finished (None for replayed history).
        duration_ms: Option<u64>,
    },
    Tool(ToolItem),
    Notice { text: String, tone: NoticeTone },
    TurnResult(TurnSummary),
}

impl ItemData {
    fn from_item(item: Item) -> Self {
        match item {
            Item::User { text, attachments, .. } => ItemData::User { text, attachments },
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
}

impl PartialEq for ItemSlot {
    fn eq(&self, other: &Self) -> bool {
        self.data == other.data
    }
}

/// A pending permission request.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingPermission {
    pub request_id: String,
    /// Raw JSON-RPC id for providers that need it echoed back (Codex/ACP).
    pub raw_id: Option<Value>,
    pub tool_name: String,
    pub summary: String,
    pub input: Value,
    pub tool_use_id: Option<String>,
    /// Options offered by the provider (ACP); empty for fixed protocols.
    pub options: Vec<PermissionOption>,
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
    /// Whether a manual title regeneration is in flight.
    pub title_pending: Signal<bool>,
    /// Whether the timeline currently shows live work (streaming text,
    /// streaming thinking, or a running tool) for the current turn.
    pub active_output: Signal<bool>,
    /// Phone prompts queued until the active turn finishes.
    pub queued: Signal<Vec<String>>,
}

impl PartialEq for SessionModel {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

#[derive(Clone, Copy)]
pub struct SessionEntry {
    pub id: SessionId,
    pub model: SessionModel,
}

/// A saved session being restored into a workspace.
#[derive(Debug, Clone)]
struct RestoredSession {
    kind: ProviderKind,
    id: String,
    title: Option<String>,
    title_source: TitleSource,
    title_stage: TitleStage,
    updated_at: u64,
    model: Option<ModelInfo>,
    effort: Option<String>,
    permission_mode: Option<String>,
    context_tokens: Option<u64>,
    context_window: Option<u64>,
    pinned: bool,
    archived: bool,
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
    "folder",
    "terminal",
    "rocket",
    "star",
    "bolt",
    "book",
    "cube",
    "heart",
];

#[derive(Debug, Clone, PartialEq, Eq, Default)]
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
        if let Some(id) = value.strip_prefix("builtin:") {
            if BUILTIN_WORKSPACE_ICONS.contains(&id) {
                return WorkspaceIcon::BuiltIn(id.to_owned());
            }
        }
        if let Some(path) = value.strip_prefix("file:") {
            if !path.is_empty() && Path::new(path).is_file() {
                return WorkspaceIcon::Image(path.to_owned());
            }
        }
        WorkspaceIcon::None
    }
}

#[derive(Clone, Copy)]
pub struct WorkspaceModel {
    pub id: WorkspaceId,
    pub path: Signal<SharedString>,
    pub sessions: Signal<Vec<SessionEntry>>,
    pub active: Signal<Option<SessionId>>,
    /// Current Git branch or detached commit (None outside a repo).
    pub git: Signal<Option<GitCheckout>>,
    /// Workspace icon (built-in, uploaded image, or discovered repository avatar).
    pub icon: Signal<WorkspaceIcon>,
    /// Custom display name; `None` shows the folder name.
    pub name: Signal<Option<SharedString>>,
    /// Whether the workspace's session list is collapsed.
    pub collapsed: Signal<bool>,
}

/// A message queued until the provider's session is ready.
#[derive(Debug, Clone)]
pub(crate) struct PendingPrompt {
    pub text: String,
    pub attachments: Vec<InputAttachment>,
}

/// Non-reactive session runtime data.
pub(crate) struct SessionRuntime {
    pub model: SessionModel,
    pub cwd: PathBuf,
    pub provider: &'static dyn Provider,
    pub process: Option<ChildHandle>,
    pub reducer: Reducer,
    pub allowed_tools: HashSet<String>,
    /// Generation of the current process event loop; events from older processes are dropped.
    pub generation: u64,
    pub history_loaded: bool,
    /// Whether a background history load is in flight.
    history_loading: bool,
    /// Model selected before a process exists; applied right after spawn.
    pub pending_model: Option<ModelInfo>,
    /// User messages waiting for a session id before they can be sent (Codex).
    pub pending_texts: Vec<PendingPrompt>,
    /// Keep file references valid until the session runtime is released.
    pub mobile_uploads: Vec<tempfile::TempDir>,
    /// Current turn id when the provider addresses interrupts by turn (Codex).
    pub current_turn_id: Option<String>,
    /// Whether the ACP session handshake completed for this process.
    pub session_ready: bool,
    /// Where the session's model catalog came from.
    pub catalog_source: CatalogSource,
    /// A provider switch is waiting for the target catalog's default model.
    pub awaiting_default_model: bool,
    /// Streaming timing of the turn in progress.
    turn_metrics: TurnMetrics,
    /// When the current turn was sent (fallback for providers without deltas).
    turn_started_at: Option<Instant>,
    /// Effort passed when the current process was launched (launch-arg providers).
    spawned_effort: Option<String>,
    /// Permission mode the current process was started with (when it applies at start).
    spawned_permission_mode: Option<PermissionMode>,
    /// ACP mode config option id (normally `mode`), when advertised.
    pub permission_config_id: Option<String>,
    /// Neutral modes the agent advertised as natively switchable.
    pub agent_permission_modes: Vec<PermissionMode>,
    /// Whether the agent reported a permission-mode catalog for this process.
    pub permission_capability_known: bool,
    /// Last mode reported by the agent (or accepted in a switch response).
    pub reported_permission_mode: Option<PermissionMode>,
    /// In-flight permission-mode switch: `(request_id, desired_mode)`.
    pub pending_permission_request: Option<(String, PermissionMode)>,
    /// Latest mode reported while a switch request was in flight.
    pub pending_permission_report: Option<PermissionMode>,
    /// A temporary busy refusal to retry once the running turn settles.
    pub permission_retry_on_idle: bool,
    /// Monotonic id of the latest title request; earlier results are dropped.
    pub title_request: u64,
}

pub(crate) struct StoreInner {
    pub workspaces: Signal<Vec<WorkspaceModel>>,
    pub active_workspace: Signal<Option<usize>>,
    /// Cached workspace file lists for `@file` mentions.
    pub file_index: RefCell<HashMap<PathBuf, Vec<String>>>,
    /// Known providers with local detection and enabled state.
    pub agents: Signal<Vec<AgentStatus>>,
    /// Whether the settings panel is shown instead of the workspace.
    pub settings_open: Signal<bool>,
    /// Tab selected in the Settings window.
    pub settings_tab: Signal<SettingsTab>,
    /// One-shot request from the menu to start renaming a session inline.
    pub session_rename_request: Signal<Option<SessionId>>,
    /// One-shot request from the menu to focus the sidebar search input.
    pub sidebar_search_focus_request: Signal<bool>,
    /// Workspace id whose standalone settings window is open.
    pub workspace_settings: Signal<Option<WorkspaceId>>,
    /// Image shown in the full-window viewer, if any.
    pub image_preview: Signal<Option<ImagePreview>>,
    /// Preferred provider for new sessions (None: automatic choice).
    pub default_agent: Signal<Option<ProviderKind>>,
    /// Preferred model per provider for new sessions. A missing entry uses
    /// the provider's default model.
    pub default_models: Signal<HashMap<ProviderKind, ModelInfo>>,
    /// Per-provider launch command and environment overrides.
    pub agent_launch: Signal<HashMap<ProviderKind, LaunchConfig>>,
    /// Model catalogs shared per provider (Settings, sessions and disk cache).
    pub agent_models: Signal<HashMap<ProviderKind, AgentModelCatalog>>,
    /// Appearance preference (System / Light / Dark).
    pub theme: Signal<ThemePreference>,
    /// Interface language (Auto / English / Chinese).
    pub language: Signal<LanguagePreference>,
    /// Whether to refine seed titles automatically after the first reply.
    pub auto_title_summary: Signal<bool>,
    /// Left sidebar width in points.
    pub sidebar_width: Signal<f32>,
    /// One-second wall clock for live elapsed labels.
    pub clock: Signal<Instant>,
    pub data_dir: Option<PathBuf>,
    /// Per-session provider runtimes.
    runtime: HashMap<SessionId, SessionRuntime>,
    next_session_id: SessionId,
    next_workspace_id: WorkspaceId,
    next_generation: u64,
    next_item_key: u64,
}

/// App state handle (`Copy`, can be captured by closures and passed to tasks: engine thread only).
#[derive(Clone, Copy)]
pub struct Store {
    inner: Stored<StoreInner>,
    /// Dynamically created signals (new workspaces, sessions, items) are owned by the
    /// root component's owner, not by short-lived event-handler or task owners.
    owner: Owner,
}

/// Tab selected in the standalone Settings window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Appearance,
    Agents,
    MobileTest,
}

/// Appearance preference chosen in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

    pub fn appearance(self) -> nsh_core::platform::Appearance {
        match self {
            ThemePreference::System => nsh_core::platform::Appearance::System,
            ThemePreference::Light => nsh_core::platform::Appearance::Light,
            ThemePreference::Dark => nsh_core::platform::Appearance::Dark,
        }
    }
}

/// The user's choice for a permission request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionDecision {
    AllowOnce,
    AllowAlways,
    Deny,
}

impl Store {
    /// Create the store and load previously saved workspaces (call once in the root component body).
    pub fn new() -> Self {
        // Integration tests use an env var to avoid reading/writing the real app data directory.
        let dir = if std::env::var_os("NSH_AGENT_IDE_NO_STATE").is_some() {
            None
        } else {
            data_dir()
        };
        let mut persisted = dir
            .as_ref()
            .map(|dir| persist::load_from(dir))
            .unwrap_or_default();
        let disabled: HashSet<String> = persisted.disabled_agents.iter().cloned().collect();
        let default_agent = persisted
            .default_agent
            .as_deref()
            .and_then(ProviderKind::from_name);
        let default_models = std::mem::take(&mut persisted.default_models)
            .into_iter()
            .filter_map(|(name, model)| {
                let kind = ProviderKind::from_name(&name)?;
                (!model.id.is_empty()).then_some((kind, model))
            })
            .collect::<HashMap<_, _>>();
        let agent_launch = std::mem::take(&mut persisted.agent_launch)
            .into_iter()
            .filter_map(|(name, config)| {
                let kind = ProviderKind::from_name(&name)?;
                let config = LaunchConfig {
                    command: config.command,
                    arguments: config.arguments,
                    env: config.env,
                    effort: config.effort,
                };
                config.is_configured().then_some((kind, config))
            })
            .collect::<HashMap<_, _>>();
        let agent_models = std::mem::take(&mut persisted.agent_model_catalogs)
            .into_iter()
            .filter_map(|(name, saved)| {
                let kind = ProviderKind::from_name(&name)?;
                if saved.schema_version < persist::MODEL_CATALOG_SCHEMA_VERSION
                    || saved.models.is_empty()
                {
                    return None;
                }
                Some((
                    kind,
                    AgentModelCatalog {
                        models: saved.models,
                        efforts: saved.efforts,
                        effort_config_id: saved.effort_config_id,
                        effort_selected: saved.effort_selected,
                        effort_allow_default: saved.effort_allow_default,
                        loaded: true,
                        loading: false,
                        fetched_at: (saved.fetched_at > 0).then_some(saved.fetched_at),
                        input_stamp: saved.input_stamp,
                        cli_version: saved.cli_version,
                        failed_at: None,
                    },
                ))
            })
            .collect::<HashMap<_, _>>();
        let theme = persisted
            .theme
            .as_deref()
            .and_then(ThemePreference::from_name)
            .unwrap_or(ThemePreference::System);
        let language = persisted
            .language
            .as_deref()
            .and_then(LanguagePreference::from_name)
            .unwrap_or(LanguagePreference::Auto);
        let auto_title_summary = persisted.auto_title_summary.unwrap_or(false);
        let sidebar_width = persisted
            .sidebar_width
            .map(clamp_sidebar_width)
            .unwrap_or(DEFAULT_SIDEBAR_WIDTH);
        let owner = Owner::current();
        let clock = signal(Instant::now());
        let store = Store {
            owner,
            inner: stored(StoreInner {
                workspaces: signal(Vec::new()),
                active_workspace: signal(None),
                file_index: RefCell::new(HashMap::new()),
                agents: signal(detect_agent_statuses(&disabled)),
                settings_open: signal(false),
                settings_tab: signal(SettingsTab::General),
                session_rename_request: signal(None),
                sidebar_search_focus_request: signal(false),
                workspace_settings: signal(None),
                image_preview: signal(None),
                default_agent: signal(default_agent),
                default_models: signal(default_models),
                agent_launch: signal(agent_launch),
                agent_models: signal(agent_models),
                theme: signal(theme),
                language: signal(language),
                auto_title_summary: signal(auto_title_summary),
                sidebar_width: signal(sidebar_width),
                clock,
                data_dir: dir,
                runtime: HashMap::new(),
                next_session_id: 1,
                next_workspace_id: 1,
                next_generation: 1,
                next_item_key: 1,
            }),
        };
        set_interval(Duration::from_secs(1), move || clock.set(Instant::now()));
        // Defaults already follow the system; avoid extra startup actions.
        if theme != ThemePreference::System {
            set_color_scheme(theme.appearance());
        }
        if language != LanguagePreference::Auto {
            apply_language(language);
        }
        store.bootstrap(persisted);
        store.probe_agent_versions();
        store
    }

    /// Allocate a stable key for a timeline slot. Slots from history and live
    /// turns share no id space, so grouping cannot key on reducer ids alone.
    pub(super) fn next_item_key(&self) -> u64 {
        self.inner.with(|i| {
            let key = i.next_item_key;
            i.next_item_key += 1;
            key
        })
    }

    /// Shared one-second clock; only live rows read it, so settled rows never re-render.
    pub fn clock_signal(&self) -> Signal<Instant> {
        self.inner.with(|i| i.clock)
    }

    /// For tests/previews only: does not read persisted state.
    pub fn empty() -> Self {
        let clock = signal(Instant::now());
        let store = Store {
            owner: Owner::current(),
            inner: stored(StoreInner {
                workspaces: signal(Vec::new()),
                active_workspace: signal(None),
                file_index: RefCell::new(HashMap::new()),
                agents: signal(detect_agent_statuses(&HashSet::new())),
                settings_open: signal(false),
                settings_tab: signal(SettingsTab::General),
                session_rename_request: signal(None),
                sidebar_search_focus_request: signal(false),
                workspace_settings: signal(None),
                image_preview: signal(None),
                default_agent: signal(None),
                default_models: signal(HashMap::new()),
                agent_launch: signal(HashMap::new()),
                agent_models: signal(HashMap::new()),
                theme: signal(ThemePreference::System),
                language: signal(LanguagePreference::Auto),
                auto_title_summary: signal(false),
                sidebar_width: signal(DEFAULT_SIDEBAR_WIDTH),
                clock,
                data_dir: None,
                runtime: HashMap::new(),
                next_session_id: 1,
                next_workspace_id: 1,
                next_generation: 1,
                next_item_key: 1,
            }),
        };
        set_interval(Duration::from_secs(1), move || clock.set(Instant::now()));
        store.probe_agent_versions();
        store
    }

    fn bootstrap(&self, persisted: persist::PersistedState) {
        for workspace in persisted.workspaces {
            let path = PathBuf::from(&workspace.path);
            if !path.is_dir() {
                continue;
            }
            let sessions: Vec<RestoredSession> = workspace
                .sessions
                .into_iter()
                .filter(|session| !session.is_empty())
                .map(|session| {
                    let kind = session
                        .provider_name()
                        .and_then(ProviderKind::from_name)
                        .unwrap_or(DEFAULT_PROVIDER);
                    let title = session
                        .title()
                        .map(str::trim)
                        .filter(|title| !title.is_empty())
                        .map(str::to_owned);
                    // Older state files only persisted user-renamed titles, so a
                    // titled entry without a source is a user title.
                    let title_source = match session.title_source() {
                        Some(name) => TitleSource::from_name(name).unwrap_or(TitleSource::User),
                        None if title.is_some() => TitleSource::User,
                        None => TitleSource::Default,
                    };
                    let title_stage = session
                        .title_stage()
                        .and_then(TitleStage::from_name)
                        .unwrap_or_else(|| {
                            if title_source == TitleSource::User {
                                TitleStage::Refined
                            } else {
                                TitleStage::Seed
                            }
                        });
                    RestoredSession {
                        kind,
                        id: session.id().to_owned(),
                        title,
                        title_source,
                        title_stage,
                        updated_at: session.updated_at(),
                        model: session.model().cloned(),
                        effort: session.effort().map(str::to_owned),
                        permission_mode: session.permission_mode().map(str::to_owned),
                        context_tokens: session.context_tokens(),
                        context_window: session.context_window(),
                        pinned: session.pinned(),
                        archived: session.archived(),
                    }
                })
                .collect();
            let icon = WorkspaceIcon::from_persisted(workspace.icon.as_deref());
            self.push_workspace(
                path,
                sessions,
                false,
                icon,
                workspace.name,
                workspace.collapsed,
            );
        }
        if let Some(index) = persisted.active_workspace {
            let count = self.workspaces_signal().with_untracked(Vec::len);
            if index < count {
                let active = self.active_workspace_signal();
                active.set(Some(index));
            }
        }
        if let Some(index) = self.active_workspace_index() {
            self.activate_workspace(index, false);
        }
        // Discover repository avatars for workspaces still on the default icon.
        let workspaces = self
            .workspaces_signal()
            .with_untracked(|list| list.to_vec());
        for workspace in workspaces {
            self.schedule_icon_discovery(workspace);
        }
    }

    pub fn workspaces_signal(&self) -> Signal<Vec<WorkspaceModel>> {
        self.inner.with(|i| i.workspaces)
    }

    fn active_workspace_signal(&self) -> Signal<Option<usize>> {
        self.inner.with(|i| i.active_workspace)
    }

    /// Reactive active workspace index for the sidebar.
    pub fn active_workspace_index_signal(&self) -> Signal<Option<usize>> {
        self.active_workspace_signal()
    }

    pub fn active_workspace_index(&self) -> Option<usize> {
        self.inner.with(|i| i.active_workspace.get())
    }

    pub fn active_workspace(&self) -> Option<WorkspaceModel> {
        let index = self.active_workspace_index()?;
        self.workspaces_signal()
            .with_untracked(|list| list.get(index).copied())
    }

    pub fn active_session(&self) -> Option<SessionModel> {
        let workspace = self.active_workspace()?;
        let active = workspace.active.get();
        workspace
            .sessions
            .with_untracked(|list| {
                list.iter()
                    .find(|entry| Some(entry.id) == active)
                    .map(|entry| entry.model)
            })
            .or_else(|| {
                workspace
                    .sessions
                    .with_untracked(|l| l.first().map(|e| e.model))
            })
    }

    /// Provider session id of the active session (None when there is no session).
    pub fn active_session_id(&self) -> Option<String> {
        self.active_session()
            .and_then(|model| model.meta.get().session_id)
    }

    /// Image currently shown in the full-window viewer.
    pub fn image_preview_signal(&self) -> Signal<Option<ImagePreview>> {
        self.inner.with(|i| i.image_preview)
    }

    /// Show an image large in the full-window viewer.
    pub fn open_image_preview(&self, src: impl Into<String>, alt: impl Into<String>) {
        self.inner.with(|i| {
            i.image_preview.set(Some(ImagePreview {
                src: src.into(),
                alt: alt.into(),
            }))
        });
    }

    /// Close the full-window image viewer.
    pub fn close_image_preview(&self) {
        self.inner.with(|i| i.image_preview.set(None));
    }

    fn session_model(&self, id: SessionId) -> Option<SessionModel> {
        self.inner.with(|i| i.runtime.get(&id).map(|rt| rt.model))
    }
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
            WorkspaceIcon::BuiltIn("star".into()).to_persisted().as_deref(),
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