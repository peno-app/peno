//! Reactive app state and session runtime.
//!
//! - Structure (workspaces, session lists, item lists) lives in signals the UI binds to;
//! - Each timeline item owns a `Signal<ItemData>`: streaming text updates only that
//!   signal and never touches other rows;
//! - Non-reactive data (process handles, reducers, pending approvals) lives in `Stored`
//!   and is only accessed on the engine thread.

pub mod persist;

pub mod composer;
mod git;
pub(crate) mod mobile;
pub use composer::{Attachment, ComposerDraft};
pub use git::GitCheckout;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use nsh_core::element::desktop::window_state;
use nsh_core::file_dialog::OpenDialog;
use nsh_core::notifications::Notification;
use nsh_core::{DialogButton, DialogButtonStyle};
use nsh_core::prelude::*;
use serde_json::Value;

use crate::agent::detect;
use crate::agent::events::{
    AgentEvent, EffortState, InputAttachment, MessageAttachment, ModelInfo, PermissionMode,
    PermissionOption, SlashCommand, TurnFinished,
};
use crate::agent::provider::{self, ALL_PROVIDERS, DEFAULT_PROVIDER, Provider, ProviderKind};
use crate::agent::reducer::{Change, Item, NoticeTone, Reducer, ToolItem, ToolStatus, TurnSummary};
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

/// Model catalog loaded for a provider in Settings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AgentModelCatalog {
    pub models: Vec<ModelInfo>,
    pub loaded: bool,
    pub loading: bool,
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
    /// Current or selected model (None: provider default).
    pub model: Option<ModelInfo>,
    /// Selected permission mode (normalized to the provider's supported modes).
    pub permission_mode: PermissionMode,
    pub cost_usd: Option<f64>,
    /// Context size of the latest turn, when the provider reports usage.
    pub context_tokens: Option<u64>,
    /// Context window of the current model, when known.
    pub context_window: Option<u64>,
    /// Last activity time (Unix milliseconds) for the sidebar's relative time.
    pub updated_at: u64,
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

/// One timeline entry: data signal + expanded state (thinking text, tool card details).
#[derive(Clone, Copy)]
pub struct ItemSlot {
    pub data: Signal<ItemData>,
    pub open: Signal<bool>,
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
    /// Current turn id when the provider addresses interrupts by turn (Codex).
    pub current_turn_id: Option<String>,
    /// Whether the ACP session handshake completed for this process.
    pub session_ready: bool,
    /// Streaming timing of the turn in progress.
    turn_metrics: TurnMetrics,
    /// When the current turn was sent (fallback for providers without deltas).
    turn_started_at: Option<Instant>,
    /// Effort passed when the current process was launched (launch-arg providers).
    spawned_effort: Option<String>,
    /// Permission mode the current process was started with (when it applies at start).
    spawned_permission_mode: Option<PermissionMode>,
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
    /// Model catalogs loaded for the Settings panel (per provider).
    pub agent_models: Signal<HashMap<ProviderKind, AgentModelCatalog>>,
    /// Appearance preference (System / Light / Dark).
    pub theme: Signal<ThemePreference>,
    /// Interface language (Auto / English / Chinese).
    pub language: Signal<LanguagePreference>,
    /// Whether to refine seed titles automatically after the first reply.
    pub auto_title_summary: Signal<bool>,
    /// Left sidebar width in points.
    pub sidebar_width: Signal<f32>,
    pub data_dir: Option<PathBuf>,
    runtime: HashMap<SessionId, SessionRuntime>,
    next_session_id: SessionId,
    next_workspace_id: WorkspaceId,
    next_generation: u64,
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
                agent_models: signal(HashMap::new()),
                theme: signal(theme),
                language: signal(language),
                auto_title_summary: signal(auto_title_summary),
                sidebar_width: signal(sidebar_width),
                data_dir: dir,
                runtime: HashMap::new(),
                next_session_id: 1,
                next_workspace_id: 1,
                next_generation: 1,
            }),
        };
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

    /// For tests/previews only: does not read persisted state.
    pub fn empty() -> Self {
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
                agent_models: signal(HashMap::new()),
                theme: signal(ThemePreference::System),
                language: signal(LanguagePreference::Auto),
                auto_title_summary: signal(false),
                sidebar_width: signal(DEFAULT_SIDEBAR_WIDTH),
                data_dir: None,
                runtime: HashMap::new(),
                next_session_id: 1,
                next_workspace_id: 1,
                next_generation: 1,
            }),
        };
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

    // --- Queries ----------------------------------------------------------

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

    /// Cached file list for a workspace, walking it on first use.
    pub fn workspace_files(&self, workspace: WorkspaceModel) -> Vec<String> {
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        if let Some(files) = self.inner.with(|i| i.file_index.borrow().get(&path).cloned()) {
            return files;
        }
        let files = composer::collect_workspace_files(&path, composer::workspace_file_limit());
        self.inner
            .with(|i| i.file_index.borrow_mut().insert(path, files.clone()));
        files
    }

    /// Ranked `@file` mention candidates for the active workspace. The cached
    /// index is queried in place, without cloning every path on each keystroke.
    pub fn search_workspace_files(&self, workspace: WorkspaceModel, query: &str) -> Vec<String> {
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        let indexed = self
            .inner
            .with(|i| i.file_index.borrow().contains_key(&path));
        if !indexed {
            let files = composer::collect_workspace_files(&path, composer::workspace_file_limit());
            self.inner
                .with(|i| i.file_index.borrow_mut().insert(path.clone(), files));
        }
        self.inner.with(|i| {
            i.file_index
                .borrow()
                .get(&path)
                .map(|files| composer::mention_candidates(files, query))
                .unwrap_or_default()
        })
    }

    pub fn agents_signal(&self) -> Signal<Vec<AgentStatus>> {
        self.inner.with(|i| i.agents)
    }

    pub fn settings_open_signal(&self) -> Signal<bool> {
        self.inner.with(|i| i.settings_open)
    }

    pub fn default_agent_signal(&self) -> Signal<Option<ProviderKind>> {
        self.inner.with(|i| i.default_agent)
    }

    pub fn default_models_signal(&self) -> Signal<HashMap<ProviderKind, ModelInfo>> {
        self.inner.with(|i| i.default_models)
    }

    pub fn agent_models_signal(&self) -> Signal<HashMap<ProviderKind, AgentModelCatalog>> {
        self.inner.with(|i| i.agent_models)
    }

    /// Default model chosen for `kind`, if any (reactive read).
    pub fn default_model_for(&self, kind: ProviderKind) -> Option<ModelInfo> {
        self.default_models_signal().get().get(&kind).cloned()
    }

    /// Reactive catalog for `kind` in the Settings panel.
    pub fn agent_model_catalog(&self, kind: ProviderKind) -> AgentModelCatalog {
        self.agent_models_signal()
            .get()
            .get(&kind)
            .cloned()
            .unwrap_or_default()
    }

    /// Set or clear the default model used by new sessions of `kind`.
    pub fn set_default_model(&self, kind: ProviderKind, model: Option<ModelInfo>) {
        let mut changed = false;
        self.default_models_signal().update(|models| match model {
            Some(model) if !model.id.is_empty() => {
                if models.get(&kind) != Some(&model) {
                    models.insert(kind, model);
                    changed = true;
                }
            }
            _ => {
                if models.remove(&kind).is_some() {
                    changed = true;
                }
            }
        });
        if changed {
            self.save_state();
        }
    }

    /// Load the model catalog for `kind` once, using a short-lived provider
    /// process; the result updates `agent_models_signal`.
    pub fn ensure_agent_models_loaded(&self, kind: ProviderKind) {
        let needed = self.agent_models_signal().with_untracked(|catalogs| {
            catalogs
                .get(&kind)
                .is_none_or(|entry| !entry.loaded && !entry.loading)
        });
        if !needed {
            return;
        }
        self.agent_models_signal().update(|catalogs| {
            let entry = catalogs.entry(kind).or_default();
            if !entry.loaded && !entry.loading {
                entry.loading = true;
            }
        });
        let installed = self.agents_signal().with_untracked(|list| {
            list.iter()
                .any(|status| status.kind == kind && status.installed)
        });
        if !installed {
            self.apply_agent_models(kind, Vec::new());
            return;
        }
        let cwd = self
            .active_workspace()
            .map(|workspace| PathBuf::from(workspace.path.get_untracked().as_ref()))
            .filter(|path| path.is_dir())
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .filter(|path| path.is_dir())
            .unwrap_or_else(std::env::temp_dir);
        let prov = provider::provider(kind);
        let program = detect::detected_path(kind)
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_else(|| prov.program());
        let adapter = prov.adapter(None);
        let (handle, mut events) = spawn_process(
            program,
            prov.launch_args(None, None, prov.default_permission_mode()),
            cwd.clone(),
            adapter,
        );
        for line in prov.initial_lines(&cwd, None, None, prov.default_permission_mode()) {
            handle.send_line(line);
        }
        if let Some(line) = prov.commands_request_line() {
            handle.send_line(line);
        }
        let request = prov.models_request_line();
        if !request.is_empty() {
            handle.send_line(request);
        }
        let store = *self;
        self.owner.run(|| {
            spawn(async move {
                let task = background(async move {
                    let deadline =
                        tokio::time::Instant::now() + std::time::Duration::from_secs(15);
                    let mut models = Vec::new();
                    loop {
                        let remaining =
                            deadline.saturating_duration_since(tokio::time::Instant::now());
                        if remaining.is_zero() {
                            break;
                        }
                        match tokio::time::timeout(remaining, events.recv()).await {
                            Ok(Some(RuntimeEvent::Agent(AgentEvent::ProviderReady))) => {
                                if let Some(line) = prov.session_open_line(&cwd, None) {
                                    handle.send_line(line);
                                }
                            }
                            Ok(Some(RuntimeEvent::Agent(AgentEvent::ModelsListed {
                                models: listed,
                            }))) => {
                                models = listed;
                                break;
                            }
                            Ok(Some(RuntimeEvent::SpawnFailed(error))) => {
                                log::warn!(
                                    "Failed to load models for {}: {error}",
                                    kind.display_name()
                                );
                                break;
                            }
                            Ok(Some(RuntimeEvent::Exited(_))) | Ok(None) => break,
                            Ok(Some(_)) => {}
                            Err(_) => break,
                        }
                    }
                    drop(handle);
                    models
                });
                let models = task.await.unwrap_or_default();
                store.apply_agent_models(kind, models);
            });
        });
    }

    fn apply_agent_models(&self, kind: ProviderKind, models: Vec<ModelInfo>) {
        self.agent_models_signal().update(|catalogs| {
            let entry = catalogs.entry(kind).or_default();
            entry.models = models;
            entry.loaded = true;
            entry.loading = false;
        });
    }

    pub fn theme_signal(&self) -> Signal<ThemePreference> {
        self.inner.with(|i| i.theme)
    }

    pub fn language_signal(&self) -> Signal<LanguagePreference> {
        self.inner.with(|i| i.language)
    }

    pub fn auto_title_summary_signal(&self) -> Signal<bool> {
        self.inner.with(|i| i.auto_title_summary)
    }

    /// Enable or disable the one-shot automatic title refinement (off by default).
    pub fn set_auto_title_summary(&self, enabled: bool) {
        if self.auto_title_summary_signal().with_untracked(|current| *current) == enabled {
            return;
        }
        self.auto_title_summary_signal().set(enabled);
        self.save_state();
    }

    pub fn sidebar_width_signal(&self) -> Signal<f32> {
        self.inner.with(|i| i.sidebar_width)
    }

    /// Set the sidebar width (clamped), persist it and save state.
    pub fn set_sidebar_width(&self, width: f32) {
        let width = clamp_sidebar_width(width);
        let signal = self.sidebar_width_signal();
        if signal.with_untracked(|current| (*current - width).abs() < 0.01) {
            return;
        }
        signal.set(width);
        self.save_state();
    }

    /// Set the interface language (Auto / English / Chinese), apply it and save it.
    pub fn set_language(&self, language: LanguagePreference) {
        if self.language_signal().with_untracked(|current| *current) == language {
            return;
        }
        self.language_signal().set(language);
        apply_language(language);
        self.save_state();
    }

    /// Set the app appearance (System / Light / Dark), apply it and save it.
    pub fn set_theme(&self, theme: ThemePreference) {
        if self.theme_signal().with_untracked(|current| *current) == theme {
            return;
        }
        self.theme_signal().set(theme);
        set_color_scheme(theme.appearance());
        self.save_state();
    }

    /// Effective default provider for new sessions, accounting for the saved
    /// preference only when that agent is currently selectable. Reads signals
    /// tracked so UI bindings update when the preference or availability changes.
    pub fn effective_default_agent(&self) -> ProviderKind {
        let available: Vec<ProviderKind> = self
            .agents_signal()
            .get()
            .into_iter()
            .filter(|status| status.selectable())
            .map(|status| status.kind)
            .collect();
        let preferred = self.default_agent_signal().get();
        resolve_default_agent(available, preferred)
    }

    /// Set the default provider for new sessions (must be currently selectable).
    pub fn set_default_agent(&self, kind: ProviderKind) {
        if !self.is_agent_available(kind) {
            return;
        }
        let current = self.default_agent_signal().with_untracked(|value| *value);
        if current == Some(kind) {
            return;
        }
        self.default_agent_signal().set(Some(kind));
        self.save_state();
    }

    pub fn settings_tab_signal(&self) -> Signal<SettingsTab> {
        self.inner.with(|i| i.settings_tab)
    }

    /// Select a tab in the Settings window.
    pub fn set_settings_tab(&self, tab: SettingsTab) {
        self.settings_tab_signal().set(tab);
    }

    pub fn open_settings(&self) {
        self.set_settings_tab(SettingsTab::General);
        self.settings_open_signal().set(true);
    }

    /// Open the Settings window on `tab`.
    pub fn open_settings_at(&self, tab: SettingsTab) {
        self.set_settings_tab(tab);
        self.settings_open_signal().set(true);
    }

    pub fn close_settings(&self) {
        self.settings_open_signal().set(false);
        // Reopening from the sidebar starts on General, as before the tab
        // moved into Store state; the menu selects its tab explicitly.
        self.settings_tab_signal().set(SettingsTab::General);
    }

    /// Reactive one-shot request to start renaming a session inline.
    pub fn session_rename_request_signal(&self) -> Signal<Option<SessionId>> {
        self.inner.with(|i| i.session_rename_request)
    }

    /// Ask the sidebar to start renaming the active session inline.
    pub fn request_rename_active_session(&self) {
        let Some(workspace) = self.active_workspace() else {
            return;
        };
        let Some(session) = self.active_session() else {
            return;
        };
        if workspace.collapsed.get_untracked() {
            self.set_workspace_collapsed(workspace.id, false);
        }
        self.session_rename_request_signal().set(Some(session.id));
    }

    /// Clear a pending inline-rename request once the row handled it.
    pub fn clear_session_rename_request(&self) {
        self.session_rename_request_signal().set(None);
    }

    /// Reactive one-shot request to focus the sidebar search input.
    pub fn sidebar_search_focus_request_signal(&self) -> Signal<bool> {
        self.inner.with(|i| i.sidebar_search_focus_request)
    }

    /// Ask the sidebar to focus its search input.
    pub fn request_sidebar_search_focus(&self) {
        self.sidebar_search_focus_request_signal().set(true);
    }

    /// Clear a pending search focus request once the sidebar handled it.
    pub fn clear_sidebar_search_focus_request(&self) {
        self.sidebar_search_focus_request_signal().set(false);
    }

    pub fn toggle_settings(&self) {
        let open = self
            .settings_open_signal()
            .with_untracked(|open| *open);
        if open {
            self.close_settings();
        } else {
            self.open_settings();
        }
    }

    /// Re-probe installed agent CLIs on this machine, keeping enabled choices.
    pub fn refresh_agents(&self) {
        let disabled = self.disabled_agent_names();
        self.agent_models_signal().set(HashMap::new());
        self.agents_signal().set(detect_agent_statuses(&disabled));
        self.normalize_default_agent();
        self.ensure_unstarted_sessions_available();
        self.save_state();
        self.probe_agent_versions();
    }

    /// Read each detected CLI's `--version` on a worker thread and update the
    /// agent list in place, so the Settings window can show version numbers.
    pub fn probe_agent_versions(&self) {
        let targets: Vec<(ProviderKind, PathBuf)> = self.agents_signal().with_untracked(|list| {
            list.iter()
                .filter(|status| status.installed)
                .filter_map(|status| {
                    status
                        .path
                        .as_ref()
                        .map(|path| (status.kind, PathBuf::from(path)))
                })
                .collect()
        });
        if targets.is_empty() {
            return;
        }
        let store = *self;
        self.owner.run(|| {
            spawn(async move {
                let handle = nsh_core::element::blocking(move || {
                    targets
                        .into_iter()
                        .map(|(kind, path)| (kind, detect::probe_version(&path)))
                        .collect::<Vec<_>>()
                });
                if let Ok(results) = handle.await {
                    store.apply_agent_versions(results);
                }
            });
        });
    }

    fn apply_agent_versions(&self, results: Vec<(ProviderKind, Option<String>)>) {
        let versions: HashMap<ProviderKind, Option<String>> = results.into_iter().collect();
        self.agents_signal().update(|list| {
            for status in list.iter_mut() {
                if let Some(version) = versions.get(&status.kind) {
                    status.version = version.clone();
                }
            }
        });
    }

    /// Enable or disable a provider. Disabled (or undetected) agents cannot be
    /// selected in the composer; unstarted sessions using one fall back to an
    /// available agent.
    pub fn set_agent_enabled(&self, kind: ProviderKind, enabled: bool) {
        let mut changed = false;
        self.agents_signal().update(|list| {
            for status in list.iter_mut() {
                if status.kind == kind && status.enabled != enabled {
                    status.enabled = enabled;
                    changed = true;
                }
            }
        });
        if !changed {
            return;
        }
        if !enabled {
            self.normalize_default_agent();
            self.switch_unstarted_sessions_from(kind);
        }
        self.save_state();
    }

    pub fn toggle_agent(&self, kind: ProviderKind) {
        let enabled = self.agents_signal().with_untracked(|list| {
            list.iter()
                .find(|status| status.kind == kind)
                .map(|status| status.enabled)
                .unwrap_or(false)
        });
        self.set_agent_enabled(kind, !enabled);
    }

    /// Whether `kind` is detected and enabled (selectable for new sessions).
    pub fn is_agent_available(&self, kind: ProviderKind) -> bool {
        self.agents_signal().with_untracked(|list| {
            list.iter()
                .any(|status| status.kind == kind && status.selectable())
        })
    }

    /// Providers currently selectable in the composer, in catalog order.
    pub fn selectable_agents(&self) -> Vec<ProviderKind> {
        self.agents_signal().with_untracked(|list| {
            list.iter()
                .filter(|status| status.selectable())
                .map(|status| status.kind)
                .collect()
        })
    }

    fn disabled_agent_names(&self) -> HashSet<String> {
        self.agents_signal().with_untracked(|list| {
            list.iter()
                .filter(|status| !status.enabled)
                .map(|status| status.kind.as_str().to_owned())
                .collect()
        })
    }

    /// Default provider for a new session: the saved preference when available,
    /// else Claude Code when available, else the first available provider, else
    /// Claude Code as a stable fallback.
    fn default_new_provider(&self) -> ProviderKind {
        let available = self.selectable_agents();
        let preferred = self.default_agent_signal().with_untracked(|value| *value);
        resolve_default_agent(available, preferred)
    }

    /// Keep the saved default pointing at an available provider after an agent
    /// is disabled or disappears from detection.
    fn normalize_default_agent(&self) {
        let Some(stored) = self.default_agent_signal().with_untracked(|value| *value) else {
            return;
        };
        if self.is_agent_available(stored) {
            return;
        }
        let available = self.selectable_agents();
        let next = if available.contains(&DEFAULT_PROVIDER) {
            Some(DEFAULT_PROVIDER)
        } else {
            available.first().copied()
        };
        self.default_agent_signal().set(next);
    }

    /// Move unstarted sessions off a provider that was just disabled.
    fn switch_unstarted_sessions_from(&self, kind: ProviderKind) {
        let fallback = self
            .selectable_agents()
            .into_iter()
            .find(|available| *available != kind);
        let Some(fallback) = fallback else {
            return;
        };
        let ids: Vec<SessionId> = self.inner.with(|i| {
            i.runtime
                .iter()
                .filter_map(|(id, rt)| {
                    let meta = rt.model.meta.get_untracked();
                    (!meta.started && meta.provider == kind).then_some(*id)
                })
                .collect()
        });
        for id in ids {
            self.set_session_provider(id, fallback);
        }
    }

    /// After a re-probe, move unstarted sessions off agents that disappeared.
    fn ensure_unstarted_sessions_available(&self) {
        let ids: Vec<(SessionId, ProviderKind)> = self.inner.with(|i| {
            i.runtime
                .iter()
                .filter_map(|(id, rt)| {
                    let meta = rt.model.meta.get_untracked();
                    (!meta.started && !self.is_agent_available(meta.provider))
                        .then_some((*id, meta.provider))
                })
                .collect()
        });
        for (id, kind) in ids {
            let fallback = self
                .selectable_agents()
                .into_iter()
                .find(|available| *available != kind);
            if let Some(fallback) = fallback {
                self.set_session_provider(id, fallback);
            }
        }
    }

    // --- Workspaces -------------------------------------------------------

    /// Show the folder picker and add the chosen folder to the workspace list.
    pub fn open_folder_dialog(&self) {
        let store = *self;
        spawn(async move {
            let dialog = OpenDialog::folders().title(if crate::i18n::chinese() {
                "选择项目文件夹"
            } else {
                "Choose Project Folder"
            });
            if let Ok(Some(paths)) = pick_paths(dialog).await {
                if let Some(path) = paths.into_iter().next() {
                    store.add_workspace(path);
                }
            }
        });
    }

    /// Add a workspace folder (or select it if it already exists).
    pub fn add_workspace(&self, path: PathBuf) {
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        let existing = self.workspaces_signal().with_untracked(|list| {
            list.iter()
                .position(|w| std::path::Path::new(w.path.get_untracked().as_ref()) == path)
        });
        let index = match existing {
            Some(index) => index,
            None => {
                // First open: include each provider's existing sessions for this directory.
                let mut sessions: Vec<RestoredSession> = Vec::new();
                for kind in provider::ALL_PROVIDERS {
                    for id in provider::provider(*kind).recent_sessions(&path, 20) {
                        sessions.push(RestoredSession {
                            kind: *kind,
                            id,
                            title: None,
                            title_source: TitleSource::Default,
                            title_stage: TitleStage::Seed,
                            updated_at: 0,
                            model: None,
                            effort: None,
                            permission_mode: None,
                        });
                    }
                }
                self.push_workspace(path, sessions, true, WorkspaceIcon::None, None, false);
                self.workspaces_signal().with_untracked(Vec::len) - 1
            }
        };
        self.activate_workspace(index, true);
        if let Some(workspace) = self
            .workspaces_signal()
            .with_untracked(|list| list.get(index).copied())
        {
            self.schedule_icon_discovery(workspace);
        }
    }

    fn push_workspace(
        &self,
        path: PathBuf,
        session_ids: Vec<RestoredSession>,
        select: bool,
        icon: WorkspaceIcon,
        name: Option<String>,
        collapsed: bool,
    ) {
        let path_text: SharedString = path.to_string_lossy().into_owned().into();
        let sessions: Vec<SessionEntry> = session_ids
            .into_iter()
            .map(|session| {
                self.create_session_entry(
                    &path,
                    Some(session.id),
                    false,
                    session.kind,
                    session.title,
                    session.title_source,
                    session.title_stage,
                    session.updated_at,
                    session.model,
                    session.effort,
                    session.permission_mode,
                )
            })
            .collect();
        let first = sessions.first().map(|entry| entry.id);
        let id = self.inner.with(|i| {
            let id = i.next_workspace_id;
            i.next_workspace_id += 1;
            id
        });
        let checkout = git::read_checkout(&path);
        let name: Option<SharedString> = name
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .map(SharedString::from);
        let (path, sessions_signal, active, git_branch, icon, name) = self.owner.run(|| {
            (
                signal(path_text),
                signal(sessions),
                signal(first),
                signal(checkout),
                signal(icon),
                signal(name),
            )
        });
        let collapsed = self.owner.run(|| signal(collapsed));
        let workspace = WorkspaceModel {
            id,
            path,
            sessions: sessions_signal,
            active,
            git: git_branch,
            icon,
            name,
            collapsed,
        };
        self.workspaces_signal().update(|list| list.push(workspace));
        if select {
            let index = self.workspaces_signal().with_untracked(Vec::len) - 1;
            self.active_workspace_signal().set(Some(index));
        }
    }

    /// Make a workspace current and make sure its active session history is loaded.
    fn activate_workspace(&self, index: usize, save: bool) {
        let Some(workspace) = self
            .workspaces_signal()
            .with_untracked(|list| list.get(index).copied())
        else {
            return;
        };
        self.active_workspace_signal().set(Some(index));
        // Bootstrap already read the checkout while building the workspace.
        if save {
            self.refresh_git_checkout(workspace);
        }
        // Create a session when there is none.
        if workspace.sessions.with_untracked(Vec::is_empty) {
            let kind = self.default_new_provider();
            self.new_session_in(workspace, kind);
        }
        let selected = workspace.active.get_untracked().or_else(|| {
            workspace
                .sessions
                .with_untracked(|list| list.first().map(|e| e.id))
        });
        self.select_session_with_save(selected, false);
        if save {
            self.save_state();
        }
    }

    /// New session (sidebar button): append an empty session to the current workspace and select it.
    pub fn new_session(&self) {
        let Some(workspace) = self.active_workspace() else {
            return;
        };
        let kind = self.default_new_provider();
        let entry = self.new_session_in(workspace, kind);
        workspace.active.set(Some(entry.id));
        self.save_state();
    }

    /// New session in a specific project (the project row's "+"): makes that
    /// project active, appends an empty session and selects it.
    pub fn new_session_in_workspace(&self, workspace: WorkspaceModel) {
        let index = self
            .workspaces_signal()
            .with_untracked(|list| list.iter().position(|w| w.id == workspace.id));
        if let Some(index) = index {
            self.active_workspace_signal().set(Some(index));
        }
        self.refresh_git_checkout(workspace);
        let kind = self.default_new_provider();
        let entry = self.new_session_in(workspace, kind);
        workspace.active.set(Some(entry.id));
        self.save_state();
    }

    fn new_session_in(&self, workspace: WorkspaceModel, kind: ProviderKind) -> SessionEntry {
        let cwd = PathBuf::from(workspace.path.get_untracked().as_ref());
        let default_model = self
            .default_models_signal()
            .with_untracked(|models| models.get(&kind).cloned());
        let entry = self.create_session_entry(
            &cwd,
            None,
            true,
            kind,
            None,
            TitleSource::Default,
            TitleStage::Seed,
            now_unix_millis(),
            default_model,
            None,
            None,
        );
        workspace.sessions.update(|list| list.push(entry));
        entry
    }

    #[allow(clippy::too_many_arguments)]
    fn create_session_entry(
        &self,
        cwd: &Path,
        session_id: Option<String>,
        history_loaded: bool,
        kind: ProviderKind,
        saved_title: Option<String>,
        title_source: TitleSource,
        title_stage: TitleStage,
        updated_at: u64,
        saved_model: Option<ModelInfo>,
        saved_effort: Option<String>,
        saved_permission_mode: Option<String>,
    ) -> SessionEntry {
        let (id, generation) = self.inner.with(|i| {
            let id = i.next_session_id;
            i.next_session_id += 1;
            let generation = i.next_generation;
            i.next_generation += 1;
            (id, generation)
        });
        let default_title = match &session_id {
            Some(stored_id) => session_title(stored_id),
            None => tr("New Session", "新建会话").to_owned(),
        };
        let saved_title = saved_title
            .map(|title| title.trim().to_owned())
            .filter(|title| !title.is_empty());
        let (title, title_source, title_stage) = match saved_title {
            Some(title) if title_source != TitleSource::Default => (title, title_source, title_stage),
            _ => (default_title, TitleSource::Default, TitleStage::Seed),
        };
        let started = session_id.is_some();
        let mut effort_state = provider::provider(kind).default_effort_state();
        if let Some(effort) = saved_effort.filter(|effort| !effort.is_empty()) {
            let supported = effort_state.options.is_empty()
                || effort_state
                    .options
                    .iter()
                    .any(|option| option.id == effort);
            if supported {
                effort_state.selected = Some(effort);
            }
        }
        // Observed Pi models carry no provider, and Pi's set_model needs one;
        // the resumed Pi session keeps its model, and the catalog refreshes it.
        let pending_model = saved_model.clone().filter(|model| {
            kind != ProviderKind::Pi || model.provider.is_some()
        });
        let context_window = saved_model
            .as_ref()
            .and_then(|model| model.context_window);
        let supported_modes = provider::provider(kind).permission_modes();
        let permission_mode = saved_permission_mode
            .as_deref()
            .and_then(PermissionMode::from_name)
            .filter(|mode| supported_modes.contains(mode))
            .unwrap_or_else(|| {
                let default = provider::provider(kind).default_permission_mode();
                if supported_modes.contains(&default) {
                    default
                } else {
                    PermissionMode::Ask
                }
            });
        let model = self.owner.run(|| SessionModel {
            id,
            meta: signal(SessionMeta {
                title,
                title_source,
                title_stage,
                status: SessionStatus::Idle,
                provider: kind,
                session_id: session_id.clone(),
                started,
                model: saved_model,
                permission_mode,
                cost_usd: None,
                context_tokens: None,
                context_window,
                updated_at: if updated_at == 0 {
                    now_unix_millis()
                } else {
                    updated_at
                },
            }),
            items: signal(Vec::new()),
            permission: signal(None),
            attention: signal(false),
            models: signal(Vec::new()),
            models_loaded: signal(false),
            draft: signal(ComposerDraft::default()),
            slash_commands: signal(Vec::new()),
            stats: signal(SessionStats::default()),
            effort: signal(effort_state),
            title_pending: signal(false),
            active_output: signal(false),
        });
        let mut reducer = Reducer::new();
        if let Some(stored_id) = &session_id {
            reducer.set_session_id(stored_id.clone());
        }
        self.inner.with(|i| {
            i.runtime.insert(
                id,
                SessionRuntime {
                    model,
                    cwd: cwd.to_path_buf(),
                    provider: provider::provider(kind),
                    process: None,
                    reducer,
                    allowed_tools: HashSet::new(),
                    generation,
                    history_loaded,
                    history_loading: false,
                    pending_model,
                    pending_texts: Vec::new(),
                    current_turn_id: None,
                    session_ready: false,
                    turn_metrics: TurnMetrics::default(),
                    turn_started_at: None,
                    spawned_effort: None,
                    spawned_permission_mode: None,
                    title_request: 0,
                },
            );
        });
        SessionEntry { id, model }
    }

    /// Select a session: clear its attention flag and load history if needed.
    pub fn select_session(&self, session: Option<SessionId>) {
        self.select_session_with_save(session, true);
    }

    fn select_session_with_save(&self, session: Option<SessionId>, save: bool) {
        let Some(workspace) = self.active_workspace() else {
            return;
        };
        if let Some(id) = session {
            // The session must belong to the current workspace.
            if !workspace
                .sessions
                .with_untracked(|list| list.iter().any(|e| e.id == id))
            {
                return;
            }
            workspace.active.set(Some(id));
        }
        if let Some(entry) = workspace.sessions.with_untracked(|list| {
            list.iter()
                .find(|entry| Some(entry.id) == workspace.active.get_untracked())
                .copied()
        }) {
            self.clear_attention(entry.model);
        }
        if let Some(id) = workspace.active.get_untracked() {
            self.ensure_history_loaded(id);
        }
        if save {
            self.save_state();
        }
    }

    fn clear_attention(&self, model: SessionModel) {
        if model.attention.get_untracked() {
            model.attention.set(false);
        }
    }

    /// Load the session transcript into the timeline (only once), reading and
    /// parsing the transcript off the UI thread so startup and session
    /// switches stay responsive.
    fn ensure_history_loaded(&self, id: SessionId) {
        let Some((cwd, stored_id, needs_load, prov)) = self.inner.with(|i| {
            let rt = i.runtime.get_mut(&id)?;
            let stored_id = rt
                .reducer
                .session_id()
                .map(str::to_owned)
                .or_else(|| rt.model.meta.get_untracked().session_id.clone());
            let needs_load = !rt.history_loaded && !rt.history_loading;
            if needs_load && stored_id.is_some() {
                rt.history_loading = true;
            }
            Some((rt.cwd.clone(), stored_id, needs_load, rt.provider))
        }) else {
            return;
        };
        if !needs_load {
            return;
        }
        let Some(stored_id) = stored_id else {
            self.inner.with(|i| {
                if let Some(rt) = i.runtime.get_mut(&id) {
                    rt.history_loaded = true;
                }
            });
            return;
        };
        let store = *self;
        spawn(async move {
            let cwd_for_load = cwd;
            let id_for_load = stored_id.clone();
            let handle = background(async move {
                prov.load_history(&cwd_for_load, &id_for_load)
            });
            let loaded = handle.await.ok().flatten();
            store.apply_loaded_history(id, stored_id, loaded);
        });
    }

    /// Apply a transcript loaded on a background thread.
    fn apply_loaded_history(
        &self,
        id: SessionId,
        stored_id: String,
        loaded: Option<(Reducer, Vec<Item>)>,
    ) {
        let exists = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&id) else {
                return false;
            };
            rt.history_loading = false;
            rt.history_loaded = true;
            true
        });
        if !exists {
            return;
        }
        let Some((replayed, items)) = loaded else {
            return;
        };
        let Some(model) = self.session_model(id) else {
            return;
        };
        let slots: Vec<ItemSlot> = self.owner.run(|| {
            items
                .into_iter()
                .map(|item| {
                    let open = matches!(
                        &item,
                        Item::Tool { tool, .. }
                            if !tool.images.is_empty() && tool.status != ToolStatus::Failed
                    );
                    ItemSlot {
                        data: signal(ItemData::from_item(item)),
                        open: signal(open),
                    }
                })
                .collect()
        });
        let history_title = items_title(&slots);
        let default_title = session_title(&stored_id);
        let meta = model.meta.get_untracked();
        let has_items = model.items.with_untracked(|list| !list.is_empty());
        if !has_items && meta.status == SessionStatus::Idle {
            self.inner.with(|i| {
                if let Some(rt) = i.runtime.get_mut(&id) {
                    rt.reducer = replayed;
                    rt.reducer.set_session_id(stored_id.clone());
                }
            });
            model.items.set(slots);
            if meta.title_source == TitleSource::Default
                && (meta.title == default_title || meta.title.is_empty())
            {
                if let Some(history_title) = history_title.clone() {
                    model.meta.update(|m| {
                        m.title = history_title;
                        m.title_source = TitleSource::Auto;
                        m.title_stage = TitleStage::Seed;
                    });
                }
            }
        } else {
            // A live message arrived while the transcript was loading: keep
            // the live reducer state and put history before it.
            model.items.update(|list| {
                let mut combined = slots;
                combined.extend(list.iter().copied());
                *list = combined;
            });
            self.inner.with(|i| {
                if let Some(rt) = i.runtime.get_mut(&id) {
                    rt.reducer.set_session_id(stored_id.clone());
                }
            });
            if meta.title_source == TitleSource::Default
                && (meta.title == default_title
                    || meta.title.is_empty()
                    || meta.title == "New Session"
                    || meta.title == "新建会话")
            {
                if let Some(history_title) = history_title {
                    model.meta.update(|m| {
                        m.title = history_title;
                        m.title_source = TitleSource::Auto;
                        m.title_stage = TitleStage::Seed;
                    });
                }
            }
        }
    }

    /// Sidebar workspace header click: make that workspace current.
    pub fn open_workspace_at(&self, index: usize) {
        self.activate_workspace(index, true);
    }

    /// Click a session in a workspace: switch to that workspace and select the session.
    pub fn select_in_workspace(&self, workspace: WorkspaceModel, session_id: SessionId) {
        if !workspace
            .sessions
            .with_untracked(|list| list.iter().any(|entry| entry.id == session_id))
        {
            return;
        }
        let index = self
            .workspaces_signal()
            .with_untracked(|list| list.iter().position(|w| w.id == workspace.id));
        if let Some(index) = index {
            self.active_workspace_signal().set(Some(index));
        }
        self.refresh_git_checkout(workspace);
        workspace.active.set(Some(session_id));
        if let Some(entry) = workspace
            .sessions
            .with_untracked(|list| list.iter().find(|entry| entry.id == session_id).copied())
        {
            self.clear_attention(entry.model);
        }
        self.ensure_history_loaded(session_id);
        self.save_state();
    }

    /// Delete one session in a workspace.
    pub fn delete_session_in(&self, workspace: WorkspaceModel, id: SessionId) {
        workspace
            .sessions
            .update(|list| list.retain(|e| e.id != id));
        self.inner.with(|i| {
            i.runtime.remove(&id);
        });
        if workspace.active.get_untracked() == Some(id) {
            let next = workspace
                .sessions
                .with_untracked(|l| l.first().map(|e| e.id));
            workspace.active.set(next);
            if next.is_none() {
                let kind = self.default_new_provider();
                let entry = self.new_session_in(workspace, kind);
                workspace.active.set(Some(entry.id));
            } else if let Some(next) = next {
                self.ensure_history_loaded(next);
            }
        }
        self.save_state();
    }

    /// Delete one session in the current workspace.
    pub fn delete_session(&self, id: SessionId) {
        let Some(workspace) = self.active_workspace() else {
            return;
        };
        self.delete_session_in(workspace, id);
    }

    /// Ask for confirmation with the system alert, then delete the active session.
    pub fn confirm_delete_active_session(&self) {
        let Some(workspace) = self.active_workspace() else {
            return;
        };
        let Some(session) = self.active_session() else {
            return;
        };
        let session_id = session.id;
        let title = session
            .meta
            .with_untracked(|meta| meta.title.clone());
        let store = *self;
        spawn(async move {
            let answer = nsh_core::element::dialog(AlertDialogRequest {
                id: 0,
                title: Some(tr("Delete session?", "删除会话？")),
                message: Some(if crate::i18n::chinese() {
                    format!("“{title}”将被永久删除，此操作无法撤销。")
                } else {
                    format!("“{title}” will be permanently deleted. This cannot be undone.")
                }),
                buttons: vec![
                    DialogButton {
                        text: tr("Cancel", "取消"),
                        style: DialogButtonStyle::Cancel,
                    },
                    DialogButton {
                        text: tr("Delete", "删除"),
                        style: DialogButtonStyle::Destructive,
                    },
                ],
                cancelable: true,
                sheet: false,
                input: None,
            })
            .await;
            if answer.index == 1 {
                store.delete_session_in(workspace, session_id);
            }
        });
    }

    // --- Workspace icons --------------------------------------------------

    pub fn workspace_by_id(&self, id: WorkspaceId) -> Option<WorkspaceModel> {
        self.workspaces_signal()
            .with_untracked(|list| list.iter().copied().find(|workspace| workspace.id == id))
    }

    /// Reactive id of the workspace whose settings window is open.
    pub fn workspace_settings_signal(&self) -> Signal<Option<WorkspaceId>> {
        self.inner.with(|i| i.workspace_settings)
    }

    /// Open the standalone workspace settings window for `id`.
    pub fn open_workspace_settings(&self, id: WorkspaceId) {
        self.inner.with(|i| i.workspace_settings.set(Some(id)));
    }

    /// Working directory the session's agent runs in.
    pub fn session_cwd(&self, session_id: SessionId) -> Option<PathBuf> {
        self.inner
            .with(|i| i.runtime.get(&session_id).map(|rt| rt.cwd.clone()))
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

    /// Close the standalone workspace settings window.
    pub fn close_workspace_settings(&self) {
        self.inner.with(|i| i.workspace_settings.set(None));
    }

    /// Set a workspace's icon (built-in, local image, or repository avatar)
    /// and persist it.
    pub fn set_workspace_icon(&self, id: WorkspaceId, icon: WorkspaceIcon) {
        let Some(workspace) = self.workspace_by_id(id) else {
            return;
        };
        if workspace.icon.with_untracked(|current| current == &icon) {
            return;
        }
        workspace.icon.set(icon);
        self.save_state();
    }

    pub fn set_workspace_icon_builtin(&self, id: WorkspaceId, icon_id: &str) {
        if !BUILTIN_WORKSPACE_ICONS.contains(&icon_id) {
            return;
        }
        self.set_workspace_icon(id, WorkspaceIcon::BuiltIn(icon_id.to_owned()));
    }

    pub fn clear_workspace_icon(&self, id: WorkspaceId) {
        self.set_workspace_icon(id, WorkspaceIcon::None);
    }

    // --- Workspace menu actions -------------------------------------------

    /// Rename a workspace; an empty or whitespace-only name resets it to the
    /// folder name. Persisted in `state.json`.
    pub fn rename_workspace(&self, id: WorkspaceId, name: Option<String>) {
        let Some(workspace) = self.workspace_by_id(id) else {
            return;
        };
        let next: Option<SharedString> = name
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .map(SharedString::from);
        if workspace.name.with_untracked(|current| current == &next) {
            return;
        }
        workspace.name.set(next);
        self.save_state();
    }

    /// Rename a session from the sidebar. The user title is persisted in
    /// `state.json` and locks out all automatic title updates.
    pub fn rename_session(&self, workspace: WorkspaceModel, id: SessionId, title: String) {
        let title = title.trim().to_owned();
        if title.is_empty() {
            return;
        }
        let Some(entry) = workspace
            .sessions
            .with_untracked(|list| list.iter().copied().find(|entry| entry.id == id))
        else {
            return;
        };
        let unchanged = entry.model.meta.with_untracked(|meta| {
            meta.title == title && meta.title_source == TitleSource::User
        });
        if unchanged {
            return;
        }
        self.inner.with(|i| {
            if let Some(rt) = i.runtime.get_mut(&id) {
                rt.title_request = rt.title_request.wrapping_add(1);
            }
        });
        entry.model.title_pending.set(false);
        entry.model.meta.update(|meta| {
            meta.title = title;
            meta.title_source = TitleSource::User;
            meta.title_stage = TitleStage::Refined;
            meta.updated_at = now_unix_millis();
        });
        self.save_state();
    }

    /// Ask the session's provider for a fresh title using the recent
    /// conversation. Explicit user action; never triggered by sending a
    /// message (automatic refinement is controlled by `auto_title_summary`).
    pub fn regenerate_session_title(&self, workspace: WorkspaceModel, id: SessionId) -> bool {
        let Some(entry) = workspace
            .sessions
            .with_untracked(|list| list.iter().copied().find(|entry| entry.id == id))
        else {
            return false;
        };
        let model = entry.model;
        if model.title_pending.get_untracked() {
            return false;
        }
        let Some((opening, recent)) = model
            .items
            .with_untracked(|slots| collect_title_material(slots))
        else {
            return false;
        };
        self.start_title_generation(id, model, opening, recent, false)
    }

    /// After a completed turn, refine a seed title once if the user opted in.
    fn maybe_refine_title_after_turn(&self, id: SessionId, model: SessionModel) {
        if !self.auto_title_summary_signal().get_untracked() {
            return;
        }
        if model.title_pending.get_untracked() {
            return;
        }
        let meta = model.meta.get_untracked();
        if meta.title_source != TitleSource::Auto || meta.title_stage != TitleStage::Seed {
            return;
        }
        let Some((opening, recent)) = model
            .items
            .with_untracked(|slots| collect_title_material(slots))
        else {
            return;
        };
        let _ = self.start_title_generation(id, model, opening, recent, true);
    }

    fn start_title_generation(
        &self,
        id: SessionId,
        model: SessionModel,
        opening: Option<String>,
        recent: String,
        automatic: bool,
    ) -> bool {
        if model.title_pending.get_untracked() {
            return false;
        }
        let previous_title = model.meta.with_untracked(|meta| meta.title.clone());
        let title_model = model
            .models
            .with_untracked(|models| crate::agent::title::pick_light_model(models));
        let Some((kind, cwd, token)) = self.inner.with(|i| {
            let rt = i.runtime.get_mut(&id)?;
            if rt.model.title_pending.get_untracked() {
                return None;
            }
            rt.title_request = rt.title_request.wrapping_add(1);
            Some((rt.provider.kind(), rt.cwd.clone(), rt.title_request))
        }) else {
            return false;
        };
        let system = crate::agent::title::title_system_prompt();
        let user = crate::agent::title::build_regenerate_user_prompt(
            &previous_title,
            opening.as_deref(),
            &recent,
        );
        model.title_pending.set(true);
        let store = *self;
        // Attach the task to the root owner: the menu that starts a manual
        // regeneration unmounts immediately, and a turn host may end too.
        self.owner.run(|| {
            spawn(async move {
                let handle = background(async move {
                    crate::agent::title::generate_title_once(
                        kind,
                        &cwd,
                        title_model.as_ref(),
                        &system,
                        &user,
                    )
                    .await
                });
                let result = match handle.await {
                    Ok(result) => result,
                    Err(_) => Err("title generation task failed".to_owned()),
                };
                store.apply_title_result(id, token, result, automatic);
            });
        });
        true
    }

    fn apply_title_result(
        &self,
        id: SessionId,
        token: u64,
        result: Result<String, String>,
        automatic: bool,
    ) {
        let current = self
            .inner
            .with(|i| i.runtime.get(&id).map(|rt| rt.title_request));
        if current != Some(token) {
            return;
        }
        let Some(model) = self.session_model(id) else {
            return;
        };
        model.title_pending.set(false);
        match result {
            Ok(title) => {
                model.meta.update(|meta| {
                    meta.title = title;
                    meta.title_source = TitleSource::Auto;
                    meta.title_stage = TitleStage::Refined;
                });
                self.save_state();
            }
            Err(error) => {
                if automatic {
                    // One automatic attempt per session: keep the seed title
                    // and mark it refined so future turns do not retry.
                    log::warn!("Automatic title refinement failed for session {id}: {error}");
                    model.meta.update(|meta| meta.title_stage = TitleStage::Refined);
                    self.save_state();
                } else {
                    log::warn!("Title regeneration failed for session {id}: {error}");
                    self.push_notice(
                        id,
                        model,
                        tr(
                            "Couldn't regenerate the title. Kept the current title.",
                            "未能重新生成标题，已保留原标题。",
                        ),
                        NoticeTone::Warning,
                    );
                }
            }
        }
    }

    /// Collapse or expand a workspace's session list; persisted in `state.json`.
    pub fn set_workspace_collapsed(&self, id: WorkspaceId, collapsed: bool) {
        let Some(workspace) = self.workspace_by_id(id) else {
            return;
        };
        if workspace.collapsed.get_untracked() == collapsed {
            return;
        }
        workspace.collapsed.set(collapsed);
        self.save_state();
    }

    /// Whether any workspace currently shows its session list (tracked for menus).
    pub fn any_workspace_expanded(&self) -> bool {
        self.workspaces_signal()
            .get()
            .iter()
            .any(|workspace| !workspace.collapsed.get())
    }

    /// Collapse or expand every workspace's session list; persisted in `state.json`.
    pub fn set_all_workspaces_collapsed(&self, collapsed: bool) {
        self.workspaces_signal().with_untracked(|list| {
            for workspace in list {
                workspace.collapsed.set(collapsed);
            }
        });
        self.save_state();
    }

    fn workspace_icons_dir(&self) -> PathBuf {
        let dir = self
            .inner
            .with(|i| i.data_dir.clone())
            .map(|dir| dir.join("workspace-icons"))
            .unwrap_or_else(|| {
                std::env::temp_dir()
                    .join(format!("nsh-agent-ide-workspace-icons-{}", std::process::id()))
            });
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    fn store_workspace_icon_bytes(
        &self,
        id: WorkspaceId,
        bytes: &[u8],
        ext: &str,
    ) -> Result<String, String> {
        let dir = self.workspace_icons_dir();
        let target = dir.join(format!("workspace-{id}.{ext}"));
        std::fs::write(&target, bytes).map_err(|error| {
            if crate::i18n::chinese() {
                format!("保存图标失败：{error}")
            } else {
                format!("Couldn't save the icon: {error}")
            }
        })?;
        let target_text = target.to_string_lossy().into_owned();
        // Remove an older image file with another extension.
        if let Some(workspace) = self.workspace_by_id(id) {
            let previous = workspace.icon.with_untracked(|icon| match icon {
                WorkspaceIcon::Image(path) => Some(PathBuf::from(path)),
                _ => None,
            });
            if let Some(previous) = previous {
                if previous != target && previous.parent() == Some(dir.as_path()) {
                    let _ = std::fs::remove_file(previous);
                }
            }
        }
        Ok(target_text)
    }

    /// Use a local image file as the workspace icon, copying it into the
    /// app's data directory so the icon survives the original being moved.
    pub fn set_workspace_icon_from_file(
        &self,
        id: WorkspaceId,
        source: &Path,
    ) -> Result<(), String> {
        const MAX_BYTES: u64 = 2 * 1024 * 1024;
        let metadata = std::fs::metadata(source).map_err(|error| {
            if crate::i18n::chinese() {
                format!("无法读取图标文件：{error}")
            } else {
                format!("Couldn't read the icon file: {error}")
            }
        })?;
        if !metadata.is_file() {
            return Err(tr("Choose an image file for the workspace icon.", "请选择图片文件作为工作区图标。"));
        }
        if metadata.len() == 0 || metadata.len() > MAX_BYTES {
            return Err(tr(
                "Workspace icons must be 2 MB or smaller.",
                "工作区图标不能超过 2 MB。",
            ));
        }
        let ext = source
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let ext = match ext.as_str() {
            "png" => "png",
            "jpg" | "jpeg" => "jpg",
            "webp" => "webp",
            "gif" => "gif",
            _ => {
                return Err(tr(
                    "Use a PNG, JPEG, WebP or GIF image.",
                    "请使用 PNG、JPEG、WebP 或 GIF 图片。",
                ))
            }
        };
        let bytes = std::fs::read(source).map_err(|error| {
            if crate::i18n::chinese() {
                format!("无法读取图标文件：{error}")
            } else {
                format!("Couldn't read the icon file: {error}")
            }
        })?;
        let saved = self.store_workspace_icon_bytes(id, &bytes, ext)?;
        self.set_workspace_icon(id, WorkspaceIcon::Image(saved));
        Ok(())
    }

    /// The GitHub repository owner of a workspace, when its `origin` remote
    /// points at GitHub.
    pub fn workspace_github_owner(&self, id: WorkspaceId) -> Option<String> {
        let workspace = self.workspace_by_id(id)?;
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        git::read_github_owner(&path)
    }

    fn schedule_icon_discovery(&self, workspace: WorkspaceModel) {
        if !matches!(workspace.icon.get_untracked(), WorkspaceIcon::None) {
            return;
        }
        let id = workspace.id;
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        if git::read_github_owner(&path).is_none() {
            return;
        }
        let store = *self;
        spawn(async move {
            let _ = store.refresh_workspace_icon_from_github(id).await;
        });
    }

    /// Fetch the repository owner's GitHub avatar for the workspace icon.
    /// Returns `Ok(false)` when the workspace has no GitHub remote.
    pub async fn refresh_workspace_icon_from_github(
        &self,
        id: WorkspaceId,
    ) -> Result<bool, String> {
        let Some(workspace) = self.workspace_by_id(id) else {
            return Ok(false);
        };
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        let Some(owner) = git::read_github_owner(&path) else {
            return Ok(false);
        };
        let url = format!("https://avatars.githubusercontent.com/{owner}?size=128");
        let request = HttpRequest::get(url)
            .header("User-Agent", "native-agent-ide")
            .header("Accept", "image/*");
        let response = fetch(request).await.map_err(|error| {
            if crate::i18n::chinese() {
                format!("获取仓库头像失败：{error}")
            } else {
                format!("Couldn't fetch the repository avatar: {error}")
            }
        })?;
        if !response.ok() {
            return Err(if crate::i18n::chinese() {
                format!("获取仓库头像失败（HTTP {}）。", response.status())
            } else {
                format!("Couldn't fetch the repository avatar (HTTP {}).", response.status())
            });
        }
        if response.body.is_empty() || response.body.len() > 2 * 1024 * 1024 {
            return Err(tr(
                "The repository avatar was empty or too large.",
                "仓库头像为空或过大。",
            ));
        }
        let content_type = response.header("content-type").unwrap_or("");
        let ext = if content_type.contains("png") {
            "png"
        } else if content_type.contains("jpeg") || content_type.contains("jpg") {
            "jpg"
        } else if content_type.contains("webp") {
            "webp"
        } else if content_type.contains("gif") {
            "gif"
        } else if content_type.starts_with("image/") {
            "png"
        } else {
            return Err(tr(
                "The repository avatar was not an image.",
                "仓库头像不是图片。",
            ));
        };
        let saved = self.store_workspace_icon_bytes(id, &response.body, ext)?;
        self.set_workspace_icon(id, WorkspaceIcon::Image(saved));
        Ok(true)
    }

    // --- Session actions --------------------------------------------------

    /// Send what is in the active session's composer draft.
    pub fn send_composer(&self) {
        let Some(workspace) = self.active_workspace() else {
            return;
        };
        let Some(session) = self.active_session() else {
            self.new_session();
            return;
        };
        let draft = session.draft.get_untracked();
        if draft.is_empty() {
            return;
        }
        let text = draft.text.trim().to_owned();
        if draft.attachments.is_empty() {
            if let Some((name, _args)) = composer::parse_leading_slash(&text) {
                if let Some(command) = composer::local_command(name) {
                    match command.name {
                        "help" => {
                            let mut lines = vec![tr("Available commands:", "可用命令：")];
                            for command in composer::LOCAL_COMMANDS {
                                lines.push(format!("/{} — {}", command.name, command.description()));
                            }
                            for command in session.slash_commands.get_untracked() {
                                let description = if command.description.is_empty() {
                                    tr("Agent command", "智能体命令")
                                } else {
                                    command.description.clone()
                                };
                                lines.push(format!("/{} — {description}", command.name));
                            }
                            lines.push(tr(
                                "Type @ to mention a workspace file.",
                                "输入 @ 可引用工作区文件。",
                            ));
                            self.push_notice(
                                session.id,
                                session,
                                lines.join("\n"),
                                NoticeTone::Info,
                            );
                        }
                        "context" => {
                            let meta = session.meta.get_untracked();
                            let message = match (meta.context_tokens, meta.context_window) {
                                (Some(tokens), Some(window)) if window > 0 => {
                                    let pct =
                                        ((tokens as f64 / window as f64) * 100.0).round() as u64;
                                    format!(
                                        "{}: {tokens} / {window} tokens ({pct}%)",
                                        tr("Context", "上下文")
                                    )
                                }
                                (Some(tokens), _) => {
                                    format!("{}: {tokens} tokens", tr("Context", "上下文"))
                                }
                                _ => tr(
                                    "No context data yet — send a message first.",
                                    "暂无上下文数据——请先发送一条消息。",
                                ),
                            };
                            self.push_notice(
                                session.id,
                                session,
                                message,
                                NoticeTone::Info,
                            );
                        }
                        "clear" => {
                            self.new_session();
                        }
                        "model" => {
                            self.push_notice(
                                session.id,
                                session,
                                tr(
                                    "Choose a model from the Model selector.",
                                    "请从模型选择器中选择一个模型。",
                                ),
                                NoticeTone::Info,
                            );
                        }
                        _ => {}
                    }
                    session.draft.update(ComposerDraft::clear);
                    return;
                }
            }
        }
        let _ = workspace;
        let attachments = draft.attachments.clone();
        if self.send_message_with_attachments(session.id, &text, attachments) {
            session.draft.update(ComposerDraft::clear);
        }
    }

    /// Send a user message to a session. Returns whether it was sent.
    pub fn send_message(&self, session_id: SessionId, text: &str) -> bool {
        self.send_message_with_attachments(session_id, text, Vec::new())
    }

    /// Send a user message with attachments to a session.
    pub fn send_message_with_attachments(
        &self,
        session_id: SessionId,
        text: &str,
        attachments: Vec<Attachment>,
    ) -> bool {
        let text = text.trim();
        if text.is_empty() && attachments.is_empty() {
            return false;
        }
        let Some(model) = self.session_model(session_id) else {
            return false;
        };
        let meta = model.meta.get_untracked();
        if meta.status != SessionStatus::Idle {
            return false;
        }
        // Convert attachments into the provider-neutral input form, resolving
        // relative paths against the session's workspace and reading image
        // bytes up front.
        let input_attachments: Vec<InputAttachment> = {
            let workspace = self
                .inner
                .with(|i| i.runtime.get(&session_id).map(|rt| rt.cwd.clone()))
                .unwrap_or_default();
            attachments
                .iter()
                .map(|attachment| {
                    let path = attachment
                        .path
                        .as_ref()
                        .or(attachment.preview.as_ref())
                        .map(|path| composer::prompt_path(&workspace, path));
                    let data = if attachment.kind == crate::agent::events::AttachmentKind::Image {
                        attachment.data.clone().or_else(|| {
                            attachment
                                .path
                                .as_ref()
                                .and_then(|path| std::fs::read(path).ok())
                        })
                    } else {
                        attachment.data.clone()
                    };
                    InputAttachment {
                        name: attachment.name.clone(),
                        mime: attachment.mime.clone(),
                        kind: attachment.kind,
                        path,
                        data,
                    }
                })
                .collect()
        };
        let message_attachments: Vec<MessageAttachment> = attachments
            .iter()
            .map(|attachment| MessageAttachment {
                name: attachment.name.clone(),
                mime: attachment.mime.clone(),
                kind: attachment.kind,
                size: attachment.size,
                preview: attachment.preview_uri(),
            })
            .collect();
        // Record the user message in the reducer and show it immediately.
        let changes = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return None;
            };
            Some(
                rt.reducer
                    .user_message_with_attachments(text, message_attachments),
            )
        });
        if let Some(changes) = changes {
            self.apply_changes(model, changes);
        }
        model
            .meta
            .update(|meta| meta.updated_at = now_unix_millis());
        if model
            .meta
            .with_untracked(|meta| meta.title_source == TitleSource::Default)
        {
            let title = if !text.is_empty() {
                seed_title(text, TITLE_MAX_CHARS)
                    .or_else(|| {
                        let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
                        Some(truncate_chars(line, TITLE_MAX_CHARS))
                    })
                    .or_else(|| {
                        attachments
                            .first()
                            .and_then(|attachment| seed_title(&attachment.name, TITLE_MAX_CHARS))
                    })
            } else {
                attachments
                    .first()
                    .and_then(|attachment| seed_title(&attachment.name, TITLE_MAX_CHARS))
                    .or_else(|| {
                        attachments
                            .first()
                            .map(|attachment| truncate_chars(&attachment.name, TITLE_MAX_CHARS))
                    })
            }
            .unwrap_or_else(|| tr("New Session", "新建会话").to_owned());
            model.meta.update(|m| {
                m.title = title;
                m.title_source = TitleSource::Auto;
                m.title_stage = TitleStage::Seed;
            });
        }
        // Start a process if none is running (passing --resume for restored sessions).
        let started = self.ensure_process(session_id);
        if !started {
            return true;
        }
        let effort_choice = self.effective_effort(model);
        let sent = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return false;
            };
            let Some(process) = rt.process.clone() else {
                return false;
            };
            let stored_id = rt
                .reducer
                .session_id()
                .map(str::to_owned)
                .or_else(|| rt.model.meta.get_untracked().session_id);
            let model_choice = rt.model.meta.get_untracked().model;
            if rt.provider.defers_prompt_until_session_ready() && !rt.session_ready {
                rt.pending_texts.push(PendingPrompt {
                    text: text.to_owned(),
                    attachments: input_attachments,
                });
            } else {
                match rt.provider.user_message_line_with_attachments(
                    text,
                    &input_attachments,
                    stored_id.as_deref(),
                    model_choice.as_ref(),
                    effort_choice.as_deref(),
                ) {
                    Some(line) => process.send_line(line),
                    // Not ready yet (no session id): queue and send once known.
                    None => rt.pending_texts.push(PendingPrompt {
                        text: text.to_owned(),
                        attachments: input_attachments,
                    }),
                }
            }
            true
        });
        if sent {
            self.inner.with(|i| {
                if let Some(rt) = i.runtime.get_mut(&session_id) {
                    rt.turn_metrics = TurnMetrics::default();
                    rt.turn_started_at = Some(Instant::now());
                }
            });
            model.stats.update(|stats| {
                stats.live_output_tokens = None;
                stats.live_active_ms = None;
                stats.live_speed_tps = None;
            });
            model.meta.update(|m| {
                m.status = SessionStatus::Running;
                m.started = true;
            });
            model.attention.set(false);
        }
        self.save_state();
        sent
    }

    /// Make sure the session has a live process; otherwise spawn one with the cwd and Claude session id.
    fn ensure_process(&self, session_id: SessionId) -> bool {
        enum Action {
            Ready,
            Spawn {
                cwd: PathBuf,
                resume: Option<String>,
                generation: u64,
                provider: &'static dyn Provider,
                launch_effort: Option<String>,
                launch_permission_mode: PermissionMode,
            },
            Missing,
        }
        let action = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return Action::Missing;
            };
            let desired_effort = if rt.provider.effort_in_launch_args() {
                rt.model.effort.get_untracked().selected.clone()
            } else {
                None
            };
            let desired_permission_mode = rt
                .model
                .meta
                .get_untracked()
                .permission_mode;
            if rt.process.is_some() {
                let effort_changed = rt.provider.effort_in_launch_args()
                    && rt.spawned_effort != desired_effort;
                let permission_mode_changed = rt.provider.permission_mode_at_start()
                    && rt.spawned_permission_mode != Some(desired_permission_mode);
                if effort_changed || permission_mode_changed {
                    // The launch-arg/handshake provider (Claude, Codex) needs a
                    // fresh process to carry the new effort or permission mode;
                    // the next spawn resumes its session.
                    rt.process = None;
                    rt.session_ready = false;
                    rt.spawned_effort = None;
                    rt.spawned_permission_mode = None;
                } else {
                    return Action::Ready;
                }
            }
            let generation = i.next_generation;
            i.next_generation += 1;
            rt.generation = generation;
            let resume = rt
                .model
                .meta
                .get_untracked()
                .session_id
                .or_else(|| rt.reducer.session_id().map(str::to_owned));
            Action::Spawn {
                cwd: rt.cwd.clone(),
                resume,
                generation,
                provider: rt.provider,
                launch_effort: desired_effort,
                launch_permission_mode: desired_permission_mode,
            }
        });
        let (cwd, resume, generation, prov, launch_effort, launch_permission_mode) = match action {
            Action::Ready => return true,
            Action::Missing => return false,
            Action::Spawn {
                cwd,
                resume,
                generation,
                provider,
                launch_effort,
                launch_permission_mode,
            } => (
                cwd,
                resume,
                generation,
                provider,
                launch_effort,
                launch_permission_mode,
            ),
        };
        let model_choice = self
            .session_model(session_id)
            .and_then(|session| session.meta.get_untracked().model);
        let program = detect::detected_path(prov.kind())
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_else(|| prov.program());
        let adapter = prov.adapter(resume.as_deref());
        let (handle, events) = spawn_process(
            program,
            prov.launch_args(
                resume.as_deref(),
                launch_effort.as_deref(),
                launch_permission_mode,
            ),
            cwd.clone(),
            adapter,
        );
        for line in prov.initial_lines(
            &cwd,
            resume.as_deref(),
            model_choice.as_ref(),
            launch_permission_mode,
        ) {
            handle.send_line(line);
        }
        if let Some(line) = prov.commands_request_line() {
            handle.send_line(line);
        }
        // A model picked before the process existed takes effect right away for
        // protocols that can switch before the session id is known. ACP waits
        // for `SessionStarted` so `session/set_model` has a session id.
        if !prov.defers_model_until_session() {
            let pending = self.inner.with(|i| {
                i.runtime
                    .get_mut(&session_id)
                    .and_then(|rt| rt.pending_model.take())
            });
            if let Some(model) = pending {
                if let Some(line) = prov.set_model_line(resume.as_deref(), &model) {
                    handle.send_line(line);
                }
            }
        }
        // A live effort command that does not need a session id (Pi) can be
        // sent right after startup; ACP waits for SessionStarted.
        if !prov.effort_in_launch_args() && !prov.defers_effort_until_session() {
            let selected = self.inner.with(|i| {
                let state = i
                    .runtime
                    .get(&session_id)?
                    .model
                    .effort
                    .get_untracked();
                state.selected.map(|effort| (effort, state.config_id))
            });
            if let Some((effort, config_id)) = selected {
                if let Some(line) =
                    prov.set_reasoning_effort_line(resume.as_deref(), config_id.as_deref(), &effort)
                {
                    handle.send_line(line);
                }
            }
        }
        let stored = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return false;
            };
            rt.process = Some(handle);
            rt.session_ready = false;
            rt.spawned_effort = launch_effort;
            rt.spawned_permission_mode = Some(launch_permission_mode);
            true
        });
        if !stored {
            return false;
        }
        let store = *self;
        self.owner.run(|| {
            spawn(async move {
                let mut events = events;
                while let Some(event) = events.recv().await {
                    if !store.handle_runtime_event(session_id, generation, event) {
                        break;
                    }
                }
            });
        });
        true
    }

    /// Stop the current turn of the active session (sends interrupt to the CLI).
    pub fn stop_active(&self) {
        let Some(session) = self.active_session() else {
            return;
        };
        self.stop_session(session.id);
    }

    pub fn stop_session(&self, session_id: SessionId) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let pending = model.permission.get_untracked();
        // Deny any pending approval first to unblock the CLI, then interrupt.
        let changes = self.inner.with(|i| {
            let rt = i.runtime.get_mut(&session_id)?;
            let thread_id = rt
                .reducer
                .session_id()
                .map(str::to_owned)
                .or_else(|| rt.model.meta.get_untracked().session_id);
            let turn_id = rt.current_turn_id.clone();
            let process = rt.process.clone();
            if let Some(process) = process {
                if let Some(pending) = &pending {
                    if let Some(line) = rt.provider.permission_line(
                        &pending.request_id,
                        pending.raw_id.as_ref(),
                        &pending.input,
                        &pending.options,
                        false,
                        false,
                        "The user stopped this turn.",
                    ) {
                        process.send_line(line);
                    }
                }
                if let Some(line) = rt
                    .provider
                    .interrupt_line(thread_id.as_deref(), turn_id.as_deref())
                {
                    process.send_line(line);
                }
            }
            Some(rt.reducer.stop())
        });
        if let Some(changes) = changes {
            self.apply_changes(model, changes);
        }
        model.permission.set(None);
        self.clear_live_speed(session_id, model);
    }

    /// The user made a choice for a permission request.
    pub fn respond_permission(&self, session_id: SessionId, decision: PermissionDecision) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let Some(pending) = model.permission.get_untracked() else {
            return;
        };
        let allow = !matches!(decision, PermissionDecision::Deny);
        let always = decision == PermissionDecision::AllowAlways;
        let changes = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return Vec::new();
            };
            if always {
                rt.allowed_tools.insert(pending.tool_name.clone());
            }
            if let Some(process) = &rt.process {
                let line = rt.provider.permission_line(
                    &pending.request_id,
                    pending.raw_id.as_ref(),
                    &pending.input,
                    &pending.options,
                    allow,
                    always,
                    "The user declined this action.",
                );
                if let Some(line) = line {
                    process.send_line(line);
                }
            }
            rt.reducer.permission_decision(&pending.request_id, allow)
        });
        self.apply_changes(model, changes);
        model.permission.set(None);
        model.meta.update(|m| {
            if m.status == SessionStatus::WaitingPermission {
                m.status = SessionStatus::Running;
            }
        });
    }

    /// Switch the provider of a session that has not started yet (the agent is
    /// locked once the first message is sent).
    pub fn set_session_provider(&self, session_id: SessionId, kind: ProviderKind) {
        if !self.is_agent_available(kind) {
            return;
        }
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let meta = model.meta.get_untracked();
        if meta.started || meta.provider == kind {
            return;
        }
        let current_permission_mode = meta.permission_mode;
        let supported_modes = provider::provider(kind).permission_modes();
        let next_permission_mode = if supported_modes.contains(&current_permission_mode) {
            current_permission_mode
        } else {
            let default = provider::provider(kind).default_permission_mode();
            if supported_modes.contains(&default) {
                default
            } else {
                PermissionMode::Ask
            }
        };
        let switched = self.inner.with(|i| {
            let generation = i.next_generation;
            i.next_generation += 1;
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return false;
            };
            rt.provider = provider::provider(kind);
            // Dropping the old handle closes its stdin so the old process exits;
            // bumping the generation makes its remaining events stale.
            rt.process = None;
            rt.reducer = Reducer::new();
            rt.allowed_tools.clear();
            rt.pending_model = None;
            rt.pending_texts.clear();
            rt.current_turn_id = None;
            rt.session_ready = false;
            rt.spawned_effort = None;
            rt.spawned_permission_mode = None;
            rt.generation = generation;
            true
        });
        if !switched {
            return;
        }
        model.meta.update(|m| {
            m.provider = kind;
            m.model = None;
            m.permission_mode = next_permission_mode;
            m.context_tokens = None;
            m.context_window = None;
            // An idle process started for the model catalog may already have
            // reported a session id of the previous provider; drop it.
            m.session_id = None;
        });
        model.models.set(Vec::new());
        model.models_loaded.set(false);
        model
            .effort
            .set(provider::provider(kind).default_effort_state());
        model.permission.set(None);
    }

    /// Choose a permission mode for a session. Switching to Full access asks
    /// for confirmation first; switching back to Ask applies immediately.
    pub fn request_session_permission_mode(&self, session_id: SessionId, mode: PermissionMode) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let meta = model.meta.get_untracked();
        if !provider::provider(meta.provider)
            .permission_modes()
            .contains(&mode)
            || meta.permission_mode == mode
        {
            return;
        }
        if mode != PermissionMode::FullAccess {
            self.set_session_permission_mode(session_id, mode);
            return;
        }
        let store = *self;
        self.owner.run(|| {
            spawn(async move {
                let answer = nsh_core::element::dialog(AlertDialogRequest {
                    id: 0,
                    title: Some(tr("Enable Full access?", "开启完全访问？")),
                    message: Some(tr(
                        "Full access lets the agent run tools and change files without asking for approval. Only use it for trusted tasks.",
                        "完全访问将允许智能体直接运行工具和修改文件，不再弹出审批。请仅在信任的任务中开启。",
                    )),
                    buttons: vec![
                        DialogButton {
                            text: tr("Cancel", "取消"),
                            style: DialogButtonStyle::Cancel,
                        },
                        DialogButton {
                            text: tr("Enable Full access", "开启完全访问"),
                            style: DialogButtonStyle::Destructive,
                        },
                    ],
                    cancelable: true,
                    sheet: false,
                    input: None,
                })
                .await;
                if answer.index == 1 {
                    store.set_session_permission_mode(session_id, PermissionMode::FullAccess);
                }
            });
        });
    }

    /// Apply a supported permission mode to a session. Providers that bake the
    /// mode into their process start (Claude, Codex) pick it up on the next
    /// spawn; ACP providers enforce Full access by auto-answering requests.
    pub fn set_session_permission_mode(&self, session_id: SessionId, mode: PermissionMode) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let meta = model.meta.get_untracked();
        if !provider::provider(meta.provider)
            .permission_modes()
            .contains(&mode)
            || meta.permission_mode == mode
        {
            return;
        }
        model.meta.update(|m| m.permission_mode = mode);
        if mode == PermissionMode::FullAccess && model.permission.get_untracked().is_some() {
            self.respond_permission(session_id, PermissionDecision::AllowOnce);
        }
        self.save_state();
    }

    /// Make sure the session's provider model catalog has been requested.
    /// Starts the session process when needed (it stays alive for the first message).
    pub fn ensure_models_loaded(&self, session_id: SessionId) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        if model.models_loaded.get_untracked() {
            return;
        }
        self.ensure_process(session_id);
        self.inner.with(|i| {
            if let Some(rt) = i.runtime.get(&session_id) {
                if let Some(process) = &rt.process {
                    let line = rt.provider.models_request_line();
                    if !line.is_empty() {
                        process.send_line(line);
                    }
                }
            }
        });
    }

    /// Select a reasoning/thinking effort level for the session. `None` means
    /// the provider/model default (when the provider offers that choice).
    pub fn set_session_effort(&self, session_id: SessionId, effort: Option<String>) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let state = model.effort.get_untracked();
        match &effort {
            Some(id) if !state.supports(id) => return,
            None if !state.allow_default => return,
            _ => {}
        }
        if state.selected == effort {
            return;
        }
        let config_id = state.config_id.clone();
        model.effort.update(|state| state.selected = effort.clone());
        if let Some(effort) = effort.as_deref() {
            let send = self.inner.with(|i| {
                let rt = i.runtime.get(&session_id)?;
                let process = rt.process.clone()?;
                if rt.provider.defers_effort_until_session() && !rt.session_ready {
                    return None;
                }
                let stored_id = rt
                    .model
                    .meta
                    .get_untracked()
                    .session_id
                    .or_else(|| rt.reducer.session_id().map(str::to_owned));
                let line = rt.provider.set_reasoning_effort_line(
                    stored_id.as_deref(),
                    config_id.as_deref(),
                    effort,
                )?;
                Some((process, line))
            });
            if let Some((process, line)) = send {
                process.send_line(line);
            }
        }
        self.save_state();
    }

    /// Select a model for the session (allowed at any time, including mid-turn).
    pub fn set_session_model(&self, session_id: SessionId, chosen: ModelInfo) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return;
            };
            let stored_id = rt
                .reducer
                .session_id()
                .map(str::to_owned)
                .or_else(|| rt.model.meta.get_untracked().session_id);
            if let Some(process) = rt.process.clone() {
                if let Some(line) = rt.provider.set_model_line(stored_id.as_deref(), &chosen) {
                    process.send_line(line);
                    if let Some(efforts_line) = rt.provider.efforts_request_line() {
                        process.send_line(efforts_line);
                    }
                    rt.pending_model = None;
                } else if rt.provider.defers_model_until_session() {
                    rt.pending_model = Some(chosen.clone());
                } else {
                    rt.pending_model = None;
                }
            } else {
                rt.pending_model = Some(chosen.clone());
            }
        });
        let chosen_window = chosen.context_window;
        let provider_kind = model.meta.get_untracked().provider;
        model.meta.update(|m| {
            m.model = Some(chosen);
            if let Some(window) = chosen_window {
                m.context_window = Some(window);
            }
        });
        if provider::provider(provider_kind).effort_tracks_model_config() {
            model.effort.update(|state| {
                state.options.clear();
                state.config_id = None;
            });
        }
        self.sync_effort_state(model);
        self.save_state();
    }

    // --- Process events ---------------------------------------------------

    /// Handle a child process event. Returns `false` when the event comes from a stale
    /// process and the event loop should exit.
    fn handle_runtime_event(
        &self,
        session_id: SessionId,
        generation: u64,
        event: RuntimeEvent,
    ) -> bool {
        let Some(model) = self.session_model(session_id) else {
            return false;
        };
        match event {
            RuntimeEvent::Agent(event) => {
                self.handle_agent_event(session_id, generation, model, event)
            }
            RuntimeEvent::Stderr(line) => {
                log::debug!("[claude stderr {session_id}] {line}");
                true
            }
            RuntimeEvent::SpawnFailed(message) => {
                let current = self
                    .inner
                    .with(|i| i.runtime.get(&session_id).map(|rt| rt.generation));
                if current != Some(generation) {
                    return false;
                }
                self.inner.with(|i| {
                    if let Some(rt) = i.runtime.get_mut(&session_id) {
                        rt.process = None;
                        rt.spawned_effort = None;
                    }
                });
                let name = model.meta.get_untracked().provider.display_name();
                self.push_notice(
                    session_id,
                    model,
                    if crate::i18n::chinese() {
                        format!("启动 {name} 失败：{message}")
                    } else {
                        format!("Failed to start {name}: {message}")
                    },
                    NoticeTone::Error,
                );
                model.meta.update(|m| m.status = SessionStatus::Idle);
                self.clear_live_speed(session_id, model);
                true
            }
            RuntimeEvent::Exited(code) => {
                let current = self
                    .inner
                    .with(|i| i.runtime.get(&session_id).map(|rt| rt.generation));
                if current != Some(generation) {
                    return false;
                }
                let was_busy = model.meta.get_untracked().status != SessionStatus::Idle;
                self.inner.with(|i| {
                    if let Some(rt) = i.runtime.get_mut(&session_id) {
                        rt.process = None;
                        rt.spawned_effort = None;
                        rt.spawned_permission_mode = None;
                    }
                });
                model.permission.set(None);
                if was_busy {
                    let name = model.meta.get_untracked().provider.display_name();
                    let text = if crate::i18n::chinese() {
                        match code {
                            Some(code) => format!("{name} 进程已退出（代码 {code}）"),
                            None => format!("{name} 进程已退出"),
                        }
                    } else {
                        match code {
                            Some(code) => format!("{name} process exited (code {code})"),
                            None => format!("{name} process exited"),
                        }
                    };
                    self.push_notice(session_id, model, text, NoticeTone::Warning);
                }
                model.meta.update(|m| m.status = SessionStatus::Idle);
                self.clear_live_speed(session_id, model);
                true
            }
        }
    }

    fn handle_agent_event(
        &self,
        session_id: SessionId,
        generation: u64,
        model: SessionModel,
        event: AgentEvent,
    ) -> bool {
        let current = self
            .inner
            .with(|i| i.runtime.get(&session_id).map(|rt| rt.generation));
        if current != Some(generation) {
            return false;
        }
        // ACP providers open/load their session only after `initialize`
        // has completed; sending `session/new` too early is rejected.
        if matches!(&event, AgentEvent::ProviderReady) {
            let (process, line) = self.inner.with(|i| {
                let Some(rt) = i.runtime.get_mut(&session_id) else {
                    return (None, None);
                };
                let resume = rt
                    .model
                    .meta
                    .get_untracked()
                    .session_id
                    .or_else(|| rt.reducer.session_id().map(str::to_owned));
                let line = rt.provider.session_open_line(&rt.cwd, resume.as_deref());
                (rt.process.clone(), line)
            });
            if let (Some(process), Some(line)) = (process, line) {
                process.send_line(line);
            }
            return true;
        }
        // Permission request: may be auto-allowed.
        let permission_request = match &event {
            AgentEvent::PermissionRequest {
                request_id,
                raw_id,
                tool_name,
                input,
                description,
                tool_use_id,
                options,
            } => Some((
                request_id.clone(),
                raw_id.clone(),
                tool_name.clone(),
                input.clone(),
                description.clone(),
                tool_use_id.clone(),
                options.clone(),
            )),
            _ => None,
        };
        if let Some((request_id, raw_id, tool_name, input, description, tool_use_id, options)) =
            permission_request
        {
            let permission_mode = model.meta.get_untracked().permission_mode;
            let auto_allow = permission_mode == PermissionMode::FullAccess
                || self.inner.with(|i| {
                    i.runtime
                        .get(&session_id)
                        .is_some_and(|rt| rt.allowed_tools.contains(&tool_name))
                });
            if auto_allow {
                let always = permission_mode == PermissionMode::FullAccess;
                self.inner.with(|i| {
                    if let Some(rt) = i.runtime.get(&session_id) {
                        if let Some(process) = &rt.process {
                            if let Some(line) = rt.provider.permission_line(
                                &request_id,
                                raw_id.as_ref(),
                                &input,
                                &options,
                                true,
                                always,
                                "",
                            ) {
                                process.send_line(line);
                            }
                        }
                    }
                });
                return true;
            }
            let summary = permission_summary(&tool_name, &input, description.as_deref());
            let pending = PendingPermission {
                request_id: request_id.clone(),
                raw_id: raw_id.clone(),
                tool_name: tool_name.clone(),
                summary: summary.clone(),
                input: input.clone(),
                tool_use_id: tool_use_id.clone(),
                options: options.clone(),
            };
            let changes = self.apply_to_reducer(
                session_id,
                AgentEvent::PermissionRequest {
                    request_id,
                    raw_id,
                    tool_name: tool_name.clone(),
                    input,
                    description,
                    tool_use_id,
                    options,
                },
            );
            self.apply_changes(model, changes);
            model.permission.set(Some(pending));
            model
                .meta
                .update(|m| m.status = SessionStatus::WaitingPermission);
            model.attention.set(true);
            self.maybe_notify(
                session_id,
                &format!("agent-need-{session_id}"),
                &tr("Approval required", "需要审批"),
                &format!("{tool_name} · {summary}"),
            );
            return true;
        }
        match &event {
            AgentEvent::TextDelta { text, .. } | AgentEvent::ThinkingDelta { text, .. } => {
                let chars = text.chars().count() as u64;
                self.record_stream_chunk(session_id, model, chars, true);
            }
            AgentEvent::TextComplete { text, .. } | AgentEvent::ThinkingComplete { text, .. } => {
                let chars = text.chars().count() as u64;
                self.record_stream_chunk(session_id, model, chars, false);
            }
            _ => {}
        }
        let turn = match &event {
            AgentEvent::TurnFinished(finished) => Some(finished.clone()),
            _ => None,
        };
        let finished_metrics = match &event {
            AgentEvent::TurnFinished(finished) => self.take_finished_metrics(session_id, finished),
            _ => None,
        };
        let started_turn = match &event {
            AgentEvent::TurnStarted { turn_id } => Some(turn_id.clone()),
            _ => None,
        };
        let session_started = matches!(
            &event,
            AgentEvent::SessionStarted {
                session_id: Some(_),
                ..
            }
        );
        let listed_models = match &event {
            AgentEvent::ModelsListed { models } => Some(models.clone()),
            _ => None,
        };
        let listed_commands = match &event {
            AgentEvent::SlashCommandsListed { commands } => Some(commands.clone()),
            _ => None,
        };
        let listed_efforts = match &event {
            AgentEvent::ReasoningEffortsListed {
                config_id,
                options,
                selected,
                allow_default,
            } => Some((
                config_id.clone(),
                options.clone(),
                selected.clone(),
                *allow_default,
            )),
            _ => None,
        };
        let changed_effort = match &event {
            AgentEvent::ReasoningEffortChanged { selected } => Some(selected.clone()),
            _ => None,
        };
        let changes = self.apply_to_reducer(session_id, event);
        self.apply_changes(model, changes);
        let mut persist_selection = false;
        if let Some(models) = listed_models {
            model.models.set(models);
            model.models_loaded.set(true);
            let current = model.meta.get_untracked().model;
            if let Some(current) = current {
                let resolved = model.models.with_untracked(|catalog| {
                    catalog
                        .iter()
                        .find(|option| current.same_model(option))
                        .cloned()
                });
                if let Some(resolved) = resolved {
                    if resolved != current {
                        model.meta.update(|m| m.model = Some(resolved));
                        persist_selection = true;
                    }
                }
            }
            self.sync_effort_state(model);
        }
        if let Some(commands) = listed_commands {
            model.slash_commands.set(commands);
        }
        if let Some((config_id, options, server_selected, allow_default)) = listed_efforts {
            let existing = model.effort.with_untracked(|state| state.selected.clone());
            let selected = if options.is_empty() {
                existing.clone()
            } else {
                match &existing {
                    Some(current) if options.iter().any(|option| option.id == *current) => {
                        Some(current.clone())
                    }
                    _ => server_selected.clone(),
                }
            };
            if existing != selected {
                persist_selection = true;
            }
            let should_apply = !options.is_empty()
                && selected
                    .as_deref()
                    .is_some_and(|id| options.iter().any(|option| option.id == id))
                && selected != server_selected;
            model.effort.set(EffortState {
                options,
                selected: selected.clone(),
                allow_default,
                config_id,
            });
            if should_apply {
                if let Some(effort) = selected {
                    let send = self.inner.with(|i| {
                        let rt = i.runtime.get(&session_id)?;
                        let process = rt.process.clone()?;
                        if !rt.provider.defers_effort_until_session() || !rt.session_ready {
                            return None;
                        }
                        let state = rt.model.effort.get_untracked();
                        if !state.supports(&effort) {
                            return None;
                        }
                        let stored_id = rt
                            .model
                            .meta
                            .get_untracked()
                            .session_id
                            .or_else(|| rt.reducer.session_id().map(str::to_owned))?;
                        let line = rt.provider.set_reasoning_effort_line(
                            Some(&stored_id),
                            state.config_id.as_deref(),
                            &effort,
                        )?;
                        Some((process, line))
                    });
                    if let Some((process, line)) = send {
                        process.send_line(line);
                    }
                }
            }
        }
        if let Some(selected) = changed_effort {
            let previous = model
                .effort
                .with_untracked(|state| state.selected.clone());
            if previous != selected {
                persist_selection = true;
            }
            model
                .effort
                .update(|state| state.selected = selected);
        }
        // A provider may learn its session id from any event (e.g. Pi's
        // get_state response); mirror it into the metadata when it changes.
        let learned_session_id = self.inner.with(|i| {
            let rt = i.runtime.get(&session_id)?;
            let id = rt.reducer.session_id()?.to_owned();
            let current = rt.model.meta.get_untracked().session_id;
            (current.as_deref() != Some(id.as_str())).then_some(id)
        });
        if let Some(id) = learned_session_id {
            model.meta.update(|m| m.session_id = Some(id));
            persist_selection = true;
        }
        if session_started {
            let apply_pending = self.inner.with(|i| {
                let Some(rt) = i.runtime.get_mut(&session_id) else {
                    return None;
                };
                rt.session_ready = true;
                let id = rt
                    .model
                    .meta
                    .get_untracked()
                    .session_id
                    .or_else(|| rt.reducer.session_id().map(str::to_owned));
                let model_line = match (rt.pending_model.take(), id.as_deref()) {
                    (Some(pending), Some(id)) => rt.provider.set_model_line(Some(id), &pending),
                    (Some(pending), None) => {
                        rt.pending_model = Some(pending);
                        None
                    }
                    _ => None,
                };
                let effort_line = if rt.provider.defers_effort_until_session()
                    && (model_line.is_none() || !rt.provider.effort_tracks_model_config())
                {
                    let state = rt.model.effort.get_untracked();
                    match (state.selected.clone(), id.as_deref()) {
                        (Some(effort), Some(id)) if state.supports(&effort) => {
                            rt.provider.set_reasoning_effort_line(
                                Some(id),
                                state.config_id.as_deref(),
                                &effort,
                            )
                        }
                        _ => None,
                    }
                } else {
                    None
                };
                Some((rt.process.clone(), model_line, effort_line))
            });
            if let Some((process, model_line, effort_line)) = apply_pending {
                if let Some(process) = process {
                    if let Some(line) = model_line {
                        process.send_line(line);
                    }
                    if let Some(line) = effort_line {
                        process.send_line(line);
                    }
                }
            }
        }
        if let Some(turn_id) = started_turn {
            self.inner.with(|i| {
                if let Some(rt) = i.runtime.get_mut(&session_id) {
                    rt.current_turn_id = Some(turn_id);
                }
            });
        }
        // Flush user messages queued while the session id was still unknown.
        let effort_choice = self.effective_effort(model);
        let (process, lines) = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return (None, Vec::new());
            };
            if rt.pending_texts.is_empty() || !rt.session_ready {
                return (None, Vec::new());
            }
            let stored_id = rt
                .reducer
                .session_id()
                .map(str::to_owned)
                .or_else(|| rt.model.meta.get_untracked().session_id);
            let Some(stored_id) = stored_id else {
                return (None, Vec::new());
            };
            let texts = std::mem::take(&mut rt.pending_texts);
            let model_choice = rt.model.meta.get_untracked().model;
            let lines: Vec<String> = texts
                .into_iter()
                .filter_map(|pending| {
                    rt.provider.user_message_line_with_attachments(
                        &pending.text,
                        &pending.attachments,
                        Some(&stored_id),
                        model_choice.as_ref(),
                        effort_choice.as_deref(),
                    )
                })
                .collect();
            (rt.process.clone(), lines)
        });
        if let Some(process) = process {
            for line in lines {
                process.send_line(line);
            }
        }
        // Likewise for the model the provider reports as current: only fill it
        // in while the user has not picked one.
        let observed_model = self.inner.with(|i| {
            i.runtime
                .get(&session_id)
                .and_then(|rt| rt.reducer.model().map(str::to_owned))
        });
        if let Some(observed) = observed_model {
            if model.meta.get_untracked().model.is_none() {
                let observed_info = ModelInfo::from_observed(observed);
                let resolved = model.models.with_untracked(|catalog| {
                    catalog
                        .iter()
                        .find(|option| observed_info.same_model(option))
                        .cloned()
                });
                model.meta.update(|m| {
                    m.model = Some(resolved.unwrap_or(observed_info));
                });
                persist_selection = true;
            }
            self.sync_effort_state(model);
        }

        let mut saved_on_turn = false;
        if let Some(finished) = turn {
            let cost = finished.total_cost_usd;
            let context_tokens = finished.usage.context_tokens();
            let context_window = self.resolve_context_window(model, finished.context_window);
            if let Some(metrics) = finished_metrics.as_ref() {
                if let Some(slot) = model
                    .items
                    .with_untracked(|items| items.last().copied())
                {
                    if matches!(slot.data.get_untracked(), ItemData::TurnResult(_)) {
                        slot.data.update(|data| {
                            if let ItemData::TurnResult(summary) = data {
                                if metrics.output_tokens > 0 {
                                    summary.output_tokens = Some(metrics.output_tokens);
                                }
                                summary.speed_tps = metrics.speed_tps;
                            }
                        });
                    }
                }
                model.stats.update(|stats| {
                    stats.turns = stats.turns.saturating_add(1);
                    stats.input_tokens = stats
                        .input_tokens
                        .saturating_add(finished.usage.input_tokens);
                    stats.output_tokens = stats
                        .output_tokens
                        .saturating_add(metrics.output_tokens);
                    stats.cache_read_tokens = stats
                        .cache_read_tokens
                        .saturating_add(finished.usage.cache_read_input_tokens);
                    stats.cache_creation_tokens = stats
                        .cache_creation_tokens
                        .saturating_add(finished.usage.cache_creation_input_tokens);
                    stats.generation_ms = stats
                        .generation_ms
                        .saturating_add(metrics.generation_ms);
                    stats.last_output_tokens = Some(metrics.output_tokens);
                    stats.last_generation_ms = Some(metrics.generation_ms);
                    stats.last_speed_tps = metrics.speed_tps;
                    if let Some(speed) = metrics.speed_tps {
                        stats.peak_speed_tps = Some(
                            stats
                                .peak_speed_tps
                                .map_or(speed, |peak| peak.max(speed)),
                        );
                    }
                    stats.live_output_tokens = None;
                    stats.live_active_ms = None;
                    stats.live_speed_tps = None;
                });
            }
            self.inner.with(|i| {
                if let Some(rt) = i.runtime.get_mut(&session_id) {
                    rt.current_turn_id = None;
                }
            });
            model.meta.update(|m| {
                m.status = SessionStatus::Idle;
                m.updated_at = now_unix_millis();
                if let Some(cost) = cost {
                    m.cost_usd = Some(cost);
                }
                if let Some(tokens) = context_tokens {
                    m.context_tokens = Some(tokens);
                }
                if let Some(window) = context_window {
                    m.context_window = Some(window);
                }
            });
            if let Some(workspace) = self.workspaces_signal().with_untracked(|list| {
                list.iter().copied().find(|workspace| {
                    workspace
                        .sessions
                        .with_untracked(|sessions| sessions.iter().any(|entry| entry.id == session_id))
                })
            }) {
                self.refresh_git_checkout(workspace);
            }
            if let Some(stored_id) = finished.session_id.clone() {
                let recorded = self.inner.with(|i| {
                    if let Some(rt) = i.runtime.get_mut(&session_id) {
                        rt.reducer.set_session_id(stored_id.clone());
                        rt.model
                    } else {
                        model
                    }
                });
                recorded.meta.update(|m| m.session_id = Some(stored_id));
            }
            // Persist when the session id changes / a new session finishes a turn.
            self.save_state();
            saved_on_turn = true;
            if !finished.is_error {
                self.maybe_refine_title_after_turn(session_id, model);
            }
            let active = self.active_session().map(|s| s.id) == Some(session_id);
            let focused = window_state().map(|s| s.focused).unwrap_or(true);
            if !focused || !active {
                model.attention.set(true);
            }
            let name = model.meta.get_untracked().provider.display_name();
            self.maybe_notify(
                session_id,
                &format!("agent-done-{session_id}"),
                &format!("{name} {}", tr("finished a turn", "已完成本轮")),
                &model.meta.get_untracked().title,
            );
        }
        if persist_selection && !saved_on_turn {
            self.save_state();
        }
        true
    }

    fn push_notice(
        &self,
        session_id: SessionId,
        model: SessionModel,
        text: String,
        tone: NoticeTone,
    ) {
        let changes = self.inner.with(|i| {
            i.runtime
                .get_mut(&session_id)
                .map(|rt| rt.reducer.apply(AgentEvent::Notice { text, tone }))
                .unwrap_or_default()
        });
        self.apply_changes(model, changes);
    }

    fn apply_to_reducer(&self, session_id: SessionId, event: AgentEvent) -> Vec<Change> {
        self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return Vec::new();
            };
            rt.reducer.apply(event)
        })
    }

    fn maybe_notify(&self, session_id: SessionId, id: &str, title: &str, body: &str) {
        let focused = window_state().map(|s| s.focused).unwrap_or(true);
        let active = self.active_session().map(|s| s.id) == Some(session_id);
        if focused && active {
            return;
        }
        let notification = Notification::new(id.to_owned(), title.to_owned(), body.to_owned());
        spawn(async move {
            let permission = notification_permission().await;
            let permission =
                if permission == nsh_core::notifications::NotificationPermission::Default {
                    request_notification_permission().await
                } else {
                    permission
                };
            if permission == nsh_core::notifications::NotificationPermission::Granted {
                let _ = show_notification(notification).await;
            }
        });
    }

    /// Window focus changed: clear the active session's attention flag when returning to the foreground.
    pub fn on_window_focus(&self, focused: bool) {
        if !focused {
            return;
        }
        self.refresh_active_git_checkout();
        self.inner.with(|i| i.file_index.borrow_mut().clear());
        if let Some(session) = self.active_session() {
            if session.attention.get_untracked() {
                session.attention.set(false);
            }
        }
    }

    /// Re-read the active workspace's checkout (window focus regained).
    fn refresh_active_git_checkout(&self) {
        if let Some(workspace) = self.active_workspace() {
            self.refresh_git_checkout(workspace);
        }
    }

    /// Re-read `workspace`'s Git checkout and update its signal only on change.
    fn refresh_git_checkout(&self, workspace: WorkspaceModel) {
        let path = PathBuf::from(workspace.path.get_untracked().as_ref());
        let next = git::read_checkout(&path);
        if workspace.git.with_untracked(|current| current != &next) {
            workspace.git.set(next);
        }
    }

    /// Context window precedence: the turn's own report (Claude's
    /// `modelUsage.contextWindow`), the selected/observed model entry, the
    /// provider catalog, then the model's catalog metadata.
    fn resolve_context_window(&self, model: SessionModel, reported: Option<u64>) -> Option<u64> {
        if let Some(window) = reported.filter(|window| *window > 0) {
            return Some(window);
        }
        let meta = model.meta.get_untracked();
        if let Some(window) = meta
            .model
            .as_ref()
            .and_then(|selected| selected.context_window)
            .filter(|window| *window > 0)
        {
            return Some(window);
        }
        let selected = meta.model.as_ref().map(ModelInfo::key);
        let by_catalog = model.models.with_untracked(|catalog| {
            catalog
                .iter()
                .find(|entry| {
                    selected.as_deref() == Some(entry.key().as_str())
                        || meta
                            .model
                            .as_ref()
                            .is_some_and(|current| current.id == entry.id)
                })
                .and_then(|entry| entry.context_window)
        });
        by_catalog.filter(|window| *window > 0)
    }

    // --- Helpers ----------------------------------------------------------

    /// Record streamed output text for the live token-speed estimate.
    fn record_stream_chunk(
        &self,
        session_id: SessionId,
        model: SessionModel,
        chars: u64,
        delta: bool,
    ) {
        if chars == 0 {
            return;
        }
        let now = Instant::now();
        let live = self.inner.with(|i| {
            let rt = i.runtime.get_mut(&session_id)?;
            if !delta && rt.turn_metrics.streamed_chars > 0 {
                return None;
            }
            let metrics = &mut rt.turn_metrics;
            if let Some(last) = metrics.last_delta_at {
                let gap_ms = now.duration_since(last).as_secs_f64() * 1000.0;
                if gap_ms <= 1500.0 {
                    metrics.active_ms += gap_ms;
                }
            }
            metrics.last_delta_at = Some(now);
            metrics.streamed_chars = metrics.streamed_chars.saturating_add(chars);
            let tokens = ((metrics.streamed_chars as f64) / 4.0).max(1.0);
            let tps = (metrics.active_ms >= 50.0)
                .then(|| tokens / (metrics.active_ms / 1000.0));
            Some((
                tokens.round() as u64,
                metrics.active_ms.round() as u64,
                tps,
            ))
        });
        if let Some((tokens, active_ms, tps)) = live {
            model.stats.update(|stats| {
                stats.live_output_tokens = Some(tokens);
                stats.live_active_ms = Some(active_ms);
                stats.live_speed_tps = tps;
            });
        }
    }

    /// Turn the streamed metrics of a finishing turn into token speed.
    fn take_finished_metrics(
        &self,
        session_id: SessionId,
        finished: &TurnFinished,
    ) -> Option<FinishedTurnMetrics> {
        let (metrics, started_at) = self.inner.with(|i| {
            let rt = i.runtime.get_mut(&session_id)?;
            let metrics = std::mem::take(&mut rt.turn_metrics);
            let started_at = rt.turn_started_at.take();
            Some((metrics, started_at))
        })?;
        let estimated = ((metrics.streamed_chars as f64) / 4.0).ceil() as u64;
        let output_tokens = if finished.usage.output_tokens > 0 {
            finished.usage.output_tokens
        } else {
            estimated
        };
        let fallback_ms = finished
            .duration_ms
            .or_else(|| started_at.map(|started| started.elapsed().as_millis() as u64))
            .unwrap_or(0);
        let generation_ms = if metrics.active_ms >= 50.0 {
            metrics.active_ms.round() as u64
        } else {
            fallback_ms
        };
        let speed_tps = (generation_ms > 0 && output_tokens > 0).then(|| {
            output_tokens as f64 / (generation_ms as f64 / 1000.0)
        });
        Some(FinishedTurnMetrics {
            output_tokens,
            generation_ms,
            speed_tps,
        })
    }

    /// Effort passed to a provider for the next turn. Codex reverts to the
    /// model's default explicitly when the user picks Default, because its
    /// thread keeps earlier per-turn overrides.
    fn effective_effort(&self, session: SessionModel) -> Option<String> {
        let state = session.effort.get_untracked();
        if let Some(selected) = state.selected {
            return Some(selected);
        }
        if session.meta.get_untracked().provider != ProviderKind::Codex {
            return None;
        }
        let meta = session.meta.get_untracked();
        let current = meta.model.as_ref()?;
        session.models.with_untracked(|models| {
            models
                .iter()
                .find(|model| {
                    model.id == current.id || model.key() == current.key()
                })
                .and_then(|model| model.default_effort.clone())
        })
    }

    /// Keep Codex's effort choices in sync with the active model catalog.
    fn sync_effort_state(&self, model: SessionModel) {
        if model.meta.get_untracked().provider != ProviderKind::Codex {
            return;
        }
        let meta = model.meta.get_untracked();
        let Some(current) = meta.model.as_ref() else {
            return;
        };
        let found = model.models.with_untracked(|models| {
            models
                .iter()
                .find(|model| model.id == current.id || model.key() == current.key())
                .cloned()
        });
        let Some(found) = found else {
            return;
        };
        if found.reasoning_efforts.is_empty() {
            model.effort.set(EffortState::default());
            return;
        }
        let options = found.reasoning_efforts;
        let selected = model.effort.with_untracked(|state| {
            state
                .selected
                .clone()
                .filter(|id| options.iter().any(|option| option.id == *id))
        });
        model.effort.set(EffortState {
            options,
            selected,
            allow_default: true,
            config_id: None,
        });
    }

    fn clear_live_speed(&self, session_id: SessionId, model: SessionModel) {
        self.inner.with(|i| {
            if let Some(rt) = i.runtime.get_mut(&session_id) {
                rt.turn_metrics = TurnMetrics::default();
                rt.turn_started_at = None;
            }
        });
        model.stats.update(|stats| {
            stats.live_output_tokens = None;
            stats.live_active_ms = None;
            stats.live_speed_tps = None;
        });
    }

    fn session_model(&self, id: SessionId) -> Option<SessionModel> {
        self.inner.with(|i| i.runtime.get(&id).map(|rt| rt.model))
    }

    fn save_state(&self) {
        let dir = self.inner.with(|i| i.data_dir.clone());
        let Some(dir) = dir else { return };
        let state = self.inner.with(|i| {
            let workspaces = i.workspaces.with_untracked(|list| {
                list.iter()
                    .map(|workspace| {
                        let sessions = workspace.sessions.with_untracked(|entries| {
                            entries
                                .iter()
                                .filter_map(|entry| {
                                    let effort = entry
                                        .model
                                        .effort
                                        .with_untracked(|state| state.selected.clone());
                                    entry.model.meta.with_untracked(|meta| {
                                        meta.session_id.clone().map(|id| {
                                            let titled =
                                                meta.title_source != TitleSource::Default;
                                            persist::PersistedSession::new(
                                                meta.provider.as_str(),
                                                id,
                                            )
                                            .with_title(
                                                titled.then(|| meta.title.clone()),
                                            )
                                            .with_title_source(titled.then(|| {
                                                meta.title_source.as_str().to_owned()
                                            }))
                                            .with_title_stage(titled.then(|| {
                                                meta.title_stage.as_str().to_owned()
                                            }))
                                            .with_updated_at(meta.updated_at)
                                            .with_model(meta.model.clone())
                                            .with_effort(effort)
                                            .with_permission_mode(Some(
                                                meta.permission_mode.as_str().to_owned(),
                                            ))
                                        })
                                    })
                                })
                                .collect()
                        });
                        persist::PersistedWorkspace {
                            path: workspace.path.with_untracked(|p| p.to_string()),
                            sessions,
                            icon: workspace.icon.with_untracked(|icon| icon.to_persisted()),
                            name: workspace
                                .name
                                .with_untracked(|name| name.as_ref().map(|name| name.to_string())),
                            collapsed: workspace.collapsed.with_untracked(|collapsed| *collapsed),
                        }
                    })
                    .collect()
            });
            let active_workspace = i.active_workspace.with_untracked(|v| *v);
            let disabled_agents = i.agents.with_untracked(|list| {
                list.iter()
                    .filter(|status| !status.enabled)
                    .map(|status| status.kind.as_str().to_owned())
                    .collect()
            });
            let default_agent = i
                .default_agent
                .with_untracked(|value| value.map(|kind| kind.as_str().to_owned()));
            let default_models = i.default_models.with_untracked(|models| {
                models
                    .iter()
                    .map(|(kind, model)| (kind.as_str().to_owned(), model.clone()))
                    .collect()
            });
            let theme = Some(
                i.theme
                    .with_untracked(|value| *value)
                    .as_str()
                    .to_owned(),
            );
            let language = Some(
                i.language
                    .with_untracked(|value| *value)
                    .as_str()
                    .to_owned(),
            );
            let auto_title_summary = Some(i.auto_title_summary.with_untracked(|value| *value));
            let sidebar_width = Some(i.sidebar_width.with_untracked(|value| *value));
            persist::PersistedState {
                workspaces,
                active_workspace,
                disabled_agents,
                default_agent,
                default_models,
                theme,
                language,
                auto_title_summary,
                sidebar_width,
            }
        });
        if let Err(error) = persist::save_to(&dir, &state) {
            log::warn!("Failed to save state.json: {error}");
        }
    }
}

// --- Free helper functions ----------------------------------------------

/// Current Unix time in milliseconds.
fn now_unix_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn resolve_default_agent(
    available: Vec<ProviderKind>,
    preferred: Option<ProviderKind>,
) -> ProviderKind {
    if let Some(preferred) = preferred {
        if available.contains(&preferred) {
            return preferred;
        }
    }
    if available.contains(&DEFAULT_PROVIDER) {
        DEFAULT_PROVIDER
    } else {
        available.first().copied().unwrap_or(DEFAULT_PROVIDER)
    }
}

fn detect_agent_statuses(disabled: &HashSet<String>) -> Vec<AgentStatus> {
    let paths = detect::search_paths();
    ALL_PROVIDERS
        .iter()
        .copied()
        .map(|kind| {
            let path = detect::resolve_program(&provider::provider(kind).program(), &paths);
            AgentStatus {
                kind,
                installed: path.is_some(),
                path: path.map(|path| path.to_string_lossy().into_owned()),
                enabled: !disabled.contains(kind.as_str()),
                version: None,
            }
        })
        .collect()
}

impl Store {
    fn apply_changes(&self, model: SessionModel, changes: Vec<Change>) {
        let owner = self.owner;
        apply_changes(owner, model, changes);
    }
}

fn apply_changes(owner: Owner, model: SessionModel, changes: Vec<Change>) {
    let refresh_active_output = changes
        .iter()
        .any(|change| !matches!(change, Change::AppendText { .. }));
    for change in changes {
        match change {
            Change::Append(item) => {
                let open = matches!(
                    &item,
                    Item::Tool { tool, .. }
                        if !tool.images.is_empty() && tool.status != ToolStatus::Failed
                );
                let slot = owner.run(|| ItemSlot {
                    data: signal(ItemData::from_item(item)),
                    open: signal(open),
                });
                model.items.update(|list| list.push(slot));
            }
            Change::AppendText { id, text } => {
                if let Some(slot) = slot_for(model, id) {
                    slot.data.update(|data| match data {
                        ItemData::Assistant { text: existing, .. }
                        | ItemData::Thinking { text: existing, .. } => existing.push_str(&text),
                        _ => {}
                    });
                }
            }
            Change::FinalizeText { id, text } => {
                if let Some(slot) = slot_for(model, id) {
                    slot.data.update(|data| match data {
                        ItemData::Assistant {
                            text: existing,
                            streaming,
                        } => {
                            *existing = text;
                            *streaming = false;
                        }
                        ItemData::Thinking {
                            text: existing,
                            streaming,
                            started_at,
                            duration_ms,
                        } => {
                            *existing = text;
                            *streaming = false;
                            if let Some(start) = started_at.take() {
                                *duration_ms = Some(start.elapsed().as_millis() as u64);
                            }
                        }
                        _ => {}
                    });
                }
            }
            Change::StopStreaming { id } => {
                if let Some(slot) = slot_for(model, id) {
                    slot.data.update(|data| match data {
                        ItemData::Assistant { streaming, .. } => *streaming = false,
                        ItemData::Thinking {
                            streaming,
                            started_at,
                            duration_ms,
                            ..
                        } => {
                            *streaming = false;
                            if let Some(start) = started_at.take() {
                                *duration_ms = Some(start.elapsed().as_millis() as u64);
                            }
                        }
                        _ => {}
                    });
                }
            }
            Change::Tool {
                id,
                status,
                result,
                images,
                is_error,
            } => {
                if let Some(slot) = slot_for(model, id) {
                    let has_images = images.as_ref().is_some_and(|images| !images.is_empty());
                    slot.data.update(|data| {
                        if let ItemData::Tool(tool) = data {
                            tool.status = status;
                            if let Some(result) = result {
                                tool.result = Some(result);
                            }
                            if let Some(images) = images {
                                tool.images = images;
                            }
                            tool.is_error = is_error;
                        }
                    });
                    if has_images && status != ToolStatus::Failed && !slot.open.get_untracked() {
                        slot.open.set(true);
                    }
                }
            }
        }
    }
    if refresh_active_output {
        let active = model.items.with_untracked(|slots| {
            slots.iter().any(|slot| match slot.data.get_untracked() {
                ItemData::Assistant { streaming: true, .. }
                | ItemData::Thinking { streaming: true, .. } => true,
                ItemData::Tool(tool) => matches!(
                    tool.status,
                    ToolStatus::Running | ToolStatus::AwaitingPermission
                ),
                _ => false,
            })
        });
        if model.active_output.with_untracked(|current| *current) != active {
            model.active_output.set(active);
        }
    }
}

fn slot_for(model: SessionModel, id: u64) -> Option<ItemSlot> {
    model
        .items
        .with_untracked(|list| list.get(id.saturating_sub(1) as usize).copied())
}

const TITLE_OPENING_CHARS: usize = 300;
const TITLE_USER_CHARS: usize = 300;
const TITLE_ASSISTANT_CHARS: usize = 400;
const TITLE_RECENT_MESSAGES: usize = 8;
const TITLE_CONTEXT_CHARS: usize = 3000;

/// Recent conversation material for a manual title regeneration:
/// `(opening, recent)` where `opening` is only set when the first user
/// message has fallen out of the recent window.
fn collect_title_material(slots: &[ItemSlot]) -> Option<(Option<String>, String)> {
    let mut messages: Vec<(&'static str, String)> = Vec::new();
    let mut opening: Option<String> = None;
    for slot in slots {
        match slot.data.get_untracked() {
            ItemData::User { text, attachments } => {
                let clean_text = text.trim();
                let attachment_names: Vec<&str> =
                    attachments.iter().map(|attachment| attachment.name.as_str()).collect();
                let mut content = clean_text.to_owned();
                if !attachment_names.is_empty() {
                    let names = attachment_names.join(", ");
                    if content.is_empty() {
                        content = format!("[Attachments: {names}]");
                    } else {
                        content.push_str(&format!("\n[Attachments: {names}]"));
                    }
                }
                if content.trim().is_empty() {
                    continue;
                }
                if opening.is_none() {
                    opening = Some(if clean_text.is_empty() {
                        format!("[Attachments: {}]", attachment_names.join(", "))
                    } else {
                        clean_text.chars().take(TITLE_OPENING_CHARS).collect()
                    });
                }
                messages.push((
                    "User",
                    content.chars().take(TITLE_USER_CHARS).collect(),
                ));
            }
            ItemData::Assistant { text, streaming } => {
                let clean_text = text.trim();
                if streaming || clean_text.is_empty() {
                    continue;
                }
                messages.push((
                    "Assistant",
                    clean_text.chars().take(TITLE_ASSISTANT_CHARS).collect(),
                ));
            }
            _ => {}
        }
    }
    if messages.is_empty() {
        return None;
    }
    let start = messages.len().saturating_sub(TITLE_RECENT_MESSAGES);
    let recent = messages[start..]
        .iter()
        .map(|(role, text)| format!("{role}: {text}"))
        .collect::<Vec<_>>()
        .join("\n");
    let recent = tail_chars(&recent, TITLE_CONTEXT_CHARS);
    let opening = if start == 0 { None } else { opening };
    Some((opening, recent))
}

fn tail_chars(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        text.to_owned()
    } else {
        text.chars().skip(count - max).collect()
    }
}

/// Title for a history timeline without a saved title: derive it from the
/// first user message with the same rules as a live session.
fn items_title(slots: &[ItemSlot]) -> Option<String> {
    for slot in slots {
        let data = slot.data.get_untracked();
        if let ItemData::User { text, attachments } = data {
            if let Some(title) = seed_title(&text, TITLE_MAX_CHARS) {
                return Some(title);
            }
            if let Some(title) = attachments
                .iter()
                .find_map(|attachment| seed_title(&attachment.name, TITLE_MAX_CHARS))
            {
                return Some(title);
            }
            if let Some(line) = text.lines().map(str::trim).find(|line| !line.is_empty()) {
                return Some(truncate_chars(line, TITLE_MAX_CHARS));
            }
        }
    }
    None
}

fn session_title(claude_id: &str) -> String {
    let short: String = claude_id.chars().take(8).collect();
    format!("{} {short}", tr("Session", "会话"))
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_owned()
    } else {
        let mut out: String = text.chars().take(max).collect();
        out.push('…');
        out
    }
}

/// One-line summary shown in the approval bar and tool cards.
pub fn permission_summary(tool_name: &str, input: &Value, description: Option<&str>) -> String {
    if let Some(text) = description.filter(|d| !d.is_empty()) {
        return truncate_chars(text, 120);
    }
    tool_input_summary(tool_name, input)
}

/// Pick the most informative field of a tool's input as a one-line summary.
pub fn tool_input_summary(tool_name: &str, input: &Value) -> String {
    let field = match tool_name {
        "Bash" | "BashOutput" => "command",
        "Read" | "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => "file_path",
        "Glob" => "pattern",
        "Grep" => "pattern",
        "WebFetch" => "url",
        "WebSearch" => "query",
        "Task" | "Agent" => "description",
        "Skill" => "skill",
        _ => "",
    };
    if !field.is_empty() {
        if let Some(value) = input.get(field).and_then(Value::as_str) {
            return truncate_chars(value, 160);
        }
    }
    let text = serde_json::to_string(input).unwrap_or_default();
    truncate_chars(&text, 160)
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
