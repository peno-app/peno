//! `Store` handle, construction/bootstrap and reactive accessors.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::compat::prelude::*;

use crate::agent::events::{InputAttachment, MessageAttachment, ModelInfo, PermissionMode};
use crate::agent::provider::{DEFAULT_PROVIDER, LaunchConfig, Provider, ProviderKind};
use crate::agent::reducer::Reducer;
use crate::agent::runtime::ChildHandle;
use crate::i18n::LanguagePreference;
use crate::quota::ProviderQuota;

use super::settings::detect_agent_statuses;
use super::types::*;
use super::{
    Attachment, Automation, AutomationRun, Bot, BotId, BotSettingsTarget, DEFAULT_SIDEBAR_WIDTH,
    SessionId, WorkspaceId, clamp_sidebar_width, persist,
};

/// A message queued until the provider's session is ready.
#[derive(Debug, Clone)]
pub(crate) struct PendingPrompt {
    pub text: String,
    pub attachments: Vec<InputAttachment>,
}

/// A mid-turn steer waiting for the provider's acknowledgement.
#[derive(Debug, Clone)]
pub(crate) struct PendingSteer {
    pub text: String,
    pub attachments: Vec<Attachment>,
    pub message_attachments: Vec<MessageAttachment>,
    /// Queue entry kept visible as "steering" until the provider accepts it.
    pub queue_id: Option<u64>,
    pub generation: u64,
    pub settled: bool,
}

/// Sequential question prompt waiting for user answers.
#[derive(Debug, Clone)]
pub(crate) struct PendingQuestion {
    pub request_id: String,
    pub questions: Vec<crate::agent::events::QuestionPrompt>,
    pub index: usize,
    pub answers: Vec<(String, serde_json::Value)>,
    /// The questions arrived through a permission request (CodeBuddy).
    pub via_permission: bool,
    /// Answer by sending a new user message (Codex async questions).
    pub answer_as_message: bool,
}

/// A live model switch and the selection to restore if it is rejected.
pub(super) struct ModelSwitch {
    pub requested: ModelInfo,
    pub previous: ModelSelection,
}

#[derive(Clone)]
pub(super) struct ModelSelection {
    pub model: Option<ModelInfo>,
    pub context_window: Option<u64>,
    pub effort: Option<String>,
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
    pub(crate) history_loading: bool,
    /// The phone can preview a restored session before its timeline is opened.
    pub(super) history_preview: super::mobile::HistoryPreview,
    /// Model selected before a process exists; applied right after spawn.
    pub pending_model: Option<ModelInfo>,
    /// Live model switches awaiting the provider's answer, oldest first.
    pub(super) model_switches: std::collections::VecDeque<ModelSwitch>,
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
    pub(super) turn_metrics: TurnMetrics,
    /// When the current turn was sent (fallback for providers without deltas).
    pub(super) turn_started_at: Option<Instant>,
    /// Effort passed when the current process was launched (launch-arg providers).
    pub(super) spawned_effort: Option<String>,
    /// Permission mode the current process was started with (when it applies at start).
    pub(super) spawned_permission_mode: Option<PermissionMode>,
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
    /// Multi-question prompt being answered one question at a time.
    pub pending_question: Option<PendingQuestion>,
    /// Monotonic id of the latest title request; earlier results are dropped.
    pub title_request: u64,
    /// In-flight steer request awaiting its provider acknowledgement.
    pub pending_steer: Option<PendingSteer>,
    /// Set after the provider definitively refused steer (old CLI builds).
    pub steer_disabled: bool,
    /// Claude steers with `priority: now`, which ends the current turn with an
    /// `error_during_execution` result before answering the injected prompt.
    /// Set while that interrupt result is expected so it can be swallowed.
    pub steer_interrupt_pending: bool,
}

pub(crate) struct StoreInner {
    pub workspaces: Signal<Vec<WorkspaceModel>>,
    pub active_workspace: Signal<Option<usize>>,
    /// Cached workspace file lists for `@file` mentions.
    pub file_index: RefCell<HashMap<PathBuf, Vec<String>>>,
    /// Cached skill catalogs per `(workspace, provider)`.
    pub skill_index: RefCell<HashMap<(PathBuf, ProviderKind), Vec<super::skills::AgentSkill>>>,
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
    /// Scheduled automations and bounded run history.
    pub automations: Signal<Vec<Automation>>,
    pub automation_runs: Signal<Vec<AutomationRun>>,
    /// Whether the standalone automations window is open.
    pub automations_open: Signal<bool>,
    /// Local bots (persona/memory identities) and the settings window target.
    pub bots: Signal<Vec<Bot>>,
    pub bot_settings: Signal<Option<BotSettingsTarget>>,
    /// Image shown in the full-window viewer, if any.
    pub image_preview: Signal<Option<ImagePreview>>,
    /// Preferred provider for new sessions (None: automatic choice).
    pub default_agent: Signal<Option<ProviderKind>>,
    /// Preferred model per provider for new sessions. A missing entry uses
    /// the provider's default model.
    pub default_models: Signal<HashMap<ProviderKind, ModelInfo>>,
    /// Preferred permission mode per provider for new sessions. A missing
    /// entry uses the provider's default permission mode.
    pub default_permission_modes: Signal<HashMap<ProviderKind, PermissionMode>>,
    /// Whether new sessions reuse the last selection (workspace, then global).
    pub remember_last_used: Signal<bool>,
    /// Last provider used for a new session.
    pub last_agent: Signal<Option<ProviderKind>>,
    /// Last model used per provider.
    pub last_models: Signal<HashMap<ProviderKind, ModelInfo>>,
    /// Last reasoning effort used per provider.
    pub last_efforts: Signal<HashMap<ProviderKind, String>>,
    /// Last permission mode used per provider.
    pub last_permission_modes: Signal<HashMap<ProviderKind, PermissionMode>>,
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
    /// What submitting a message does while a turn is running.
    pub follow_up_behavior: Signal<FollowUpBehavior>,
    /// Whether to prevent idle system sleep for phone remote control.
    pub prevent_sleep: Signal<bool>,
    /// Whether the daemon accepts LAN direct phone connections.
    pub lan_access: Signal<bool>,
    /// Explicit HTTP proxy URL for usage requests and agent processes.
    pub http_proxy: Signal<String>,
    /// Comma-separated hosts that bypass the explicit HTTP proxy.
    pub http_proxy_bypass: Signal<String>,
    /// Explicit quota provider selection; `None` follows enabled agents.
    pub quota_providers: Signal<Option<Vec<ProviderKind>>>,
    /// Left sidebar width in points.
    pub sidebar_width: Signal<f32>,
    /// Provider usage and quota cards refreshed in the background.
    pub quotas: Signal<Vec<ProviderQuota>>,
    /// Providers queued for a quota refresh.
    pub quota_refresh_pending: Signal<Vec<ProviderKind>>,
    /// Providers currently being refreshed in the background.
    pub quota_refresh_in_flight: Signal<Vec<ProviderKind>>,
    /// One-second wall clock for live elapsed labels.
    pub clock: Signal<Instant>,
    pub data_dir: Option<PathBuf>,
    pub(super) persist: Option<super::persist::PersistWriter>,
    pub(super) save_pending: bool,
    pub(super) save_deadline: Option<Instant>,
    /// Per-session provider runtimes.
    pub(super) runtime: HashMap<SessionId, SessionRuntime>,
    pub(super) next_session_id: SessionId,
    pub(super) next_workspace_id: WorkspaceId,
    pub(super) next_generation: u64,
    pub(super) next_item_key: u64,
    pub(super) next_automation_id: u64,
    pub(super) next_automation_run_id: u64,
    pub(super) next_bot_id: BotId,
    pub(super) next_queued_id: u64,
}

/// App state handle (`Copy`, can be captured by closures and passed to tasks: engine thread only).
#[derive(Clone, Copy)]
pub struct Store {
    pub(super) inner: Stored<StoreInner>,
    /// Dynamically created signals (new workspaces, sessions, items) are owned by the
    /// root component's owner, not by short-lived event-handler or task owners.
    pub(super) owner: Owner,
}

impl Default for Store {
    fn default() -> Self {
        Self::new()
    }
}

fn restored_session(session: persist::PersistedSession) -> RestoredSession {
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
        model_log: session.model_log(),
        kind,
        id: session.id().to_owned(),
        title,
        title_source,
        title_stage,
        updated_at: session.updated_at(),
        model: session.model().cloned(),
        effort: session.effort().map(str::to_owned),
        efforts_by_model: session.effort_by_model(),
        permission_mode: session.permission_mode().map(str::to_owned),
        context_tokens: session.context_tokens(),
        context_window: session.context_window(),
        pinned: session.pinned(),
        archived: session.archived(),
        automation_id: session.automation_id(),
        bot_id: session.bot_id(),
        bot_home: session.bot_home(),
        preview: session.preview().map(str::to_owned),
    }
}

impl Store {
    /// Create the store and load previously saved workspaces (call once in the root component body).
    pub fn new() -> Self {
        // Integration tests use an env var to avoid reading/writing the real app data directory.
        let dir = if std::env::var_os("NSH_PENO_NO_STATE").is_some() {
            None
        } else {
            data_dir()
        };
        let mut persisted = dir
            .as_ref()
            .map(|dir| persist::load_from(dir))
            .unwrap_or_default();
        let mut automation_file = dir
            .as_ref()
            .map(|dir| super::automations::load_automations_file(dir))
            .unwrap_or_default();
        super::automations::prune_runs(&mut automation_file.runs);
        let recovered_automation_runs = super::automations::recover_interrupted_runs(
            &mut automation_file.runs,
            super::helpers::now_unix_millis(),
        );
        let next_automation_id = automation_file
            .automations
            .iter()
            .map(|automation| automation.id)
            .max()
            .unwrap_or(0)
            + 1;
        let next_automation_run_id = automation_file
            .runs
            .iter()
            .map(|run| run.id)
            .max()
            .unwrap_or(0)
            + 1;
        let saved_bots = dir
            .as_ref()
            .map(|dir| super::bots::load_bots_file(dir))
            .unwrap_or_default();
        let next_bot_id = saved_bots.iter().map(|bot| bot.id).max().unwrap_or(0) + 1;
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
        let default_permission_modes = std::mem::take(&mut persisted.default_permission_modes)
            .into_iter()
            .filter_map(|(name, mode)| {
                let kind = ProviderKind::from_name(&name)?;
                let mode = PermissionMode::from_name(&mode)?;
                crate::agent::provider::provider(kind)
                    .permission_modes()
                    .contains(&mode)
                    .then_some((kind, mode))
            })
            .collect::<HashMap<_, _>>();
        let remember_last_used = persisted.remember_last_used.unwrap_or(true);
        let last_agent = persisted
            .last_agent
            .as_deref()
            .and_then(ProviderKind::from_name);
        let last_models = std::mem::take(&mut persisted.last_models)
            .into_iter()
            .filter_map(|(name, model)| {
                let kind = ProviderKind::from_name(&name)?;
                (!model.id.is_empty()).then_some((kind, model))
            })
            .collect::<HashMap<_, _>>();
        let last_efforts = std::mem::take(&mut persisted.last_efforts)
            .into_iter()
            .filter_map(|(name, effort)| {
                let kind = ProviderKind::from_name(&name)?;
                let effort = effort.trim();
                (!effort.is_empty()).then_some((kind, effort.to_owned()))
            })
            .collect::<HashMap<_, _>>();
        let last_permission_modes = std::mem::take(&mut persisted.last_permission_modes)
            .into_iter()
            .filter_map(|(name, mode)| {
                let kind = ProviderKind::from_name(&name)?;
                let mode = PermissionMode::from_name(&mode)?;
                crate::agent::provider::provider(kind)
                    .permission_modes()
                    .contains(&mode)
                    .then_some((kind, mode))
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
                        model_efforts: saved.model_efforts,
                        loaded: true,
                        loading: false,
                        fetched_at: (saved.fetched_at > 0).then_some(saved.fetched_at),
                        input_stamp: saved.input_stamp,
                        cli_version: saved.cli_version,
                        failed_at: None,
                        last_attempt_at: None,
                        last_error: None,
                        consecutive_failures: 0,
                        next_retry_at: None,
                        probe_generation: 0,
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
        if persisted.language.is_some() {
            crate::i18n::apply_language(language);
        }
        let auto_title_summary = persisted.auto_title_summary.unwrap_or(false);
        let follow_up_behavior = persisted
            .follow_up_behavior
            .as_deref()
            .and_then(FollowUpBehavior::from_name)
            .unwrap_or_default();
        let prevent_sleep = persisted.prevent_sleep.unwrap_or(false);
        let lan_access = persisted.lan_access.unwrap_or(false);
        let http_proxy = persisted.http_proxy.take().unwrap_or_default();
        let http_proxy_bypass = persisted.http_proxy_bypass.take().unwrap_or_default();
        let quota_providers = persisted.quota_providers.take().map(|names| {
            crate::quota::SUPPORTED_PROVIDERS
                .iter()
                .copied()
                .filter(|kind| names.iter().any(|name| name == kind.as_str()))
                .collect::<Vec<_>>()
        });
        let agents = detect_agent_statuses(&disabled);
        let sidebar_width = persisted
            .sidebar_width
            .map(clamp_sidebar_width)
            .unwrap_or(DEFAULT_SIDEBAR_WIDTH);
        let owner = Owner::current();
        let clock = signal(Instant::now());
        let persist = dir
            .as_ref()
            .map(|dir| persist::PersistWriter::start(dir.clone()));
        let store = Store {
            owner,
            inner: stored(StoreInner {
                workspaces: signal(Vec::new()),
                active_workspace: signal(None),
                file_index: RefCell::new(HashMap::new()),
                skill_index: RefCell::new(HashMap::new()),
                agents: signal(agents),
                settings_open: signal(false),
                settings_tab: signal(SettingsTab::General),
                session_rename_request: signal(None),
                sidebar_search_focus_request: signal(false),
                workspace_settings: signal(None),
                automations: signal(automation_file.automations),
                automation_runs: signal(automation_file.runs),
                automations_open: signal(false),
                bots: signal(saved_bots),
                bot_settings: signal(None),
                image_preview: signal(None),
                default_agent: signal(default_agent),
                default_models: signal(default_models),
                default_permission_modes: signal(default_permission_modes),
                remember_last_used: signal(remember_last_used),
                last_agent: signal(last_agent),
                last_models: signal(last_models),
                last_efforts: signal(last_efforts),
                last_permission_modes: signal(last_permission_modes),
                agent_launch: signal(agent_launch),
                agent_models: signal(agent_models),
                theme: signal(theme),
                language: signal(language),
                auto_title_summary: signal(auto_title_summary),
                follow_up_behavior: signal(follow_up_behavior),
                prevent_sleep: signal(prevent_sleep),
                lan_access: signal(lan_access),
                http_proxy: signal(http_proxy),
                http_proxy_bypass: signal(http_proxy_bypass),
                quota_providers: signal(quota_providers),
                sidebar_width: signal(sidebar_width),
                // Selection only determines which adapters to check, not which accounts exist.
                quotas: signal(Vec::new()),
                quota_refresh_pending: signal(Vec::new()),
                quota_refresh_in_flight: signal(Vec::new()),
                clock,
                data_dir: dir,
                persist,
                save_pending: false,
                save_deadline: None,
                runtime: HashMap::new(),
                next_session_id: 1,
                next_workspace_id: 1,
                next_generation: 1,
                next_item_key: 1,
                next_automation_id,
                next_automation_run_id,
                next_bot_id,
                next_queued_id: 1,
            }),
        };
        set_interval(Duration::from_secs(1), move || {
            clock.set_silent(Instant::now())
        });
        set_interval(Duration::from_secs(30), move || {
            store.evaluate_due_automations();
        });
        set_timeout(Duration::from_millis(500), move || {
            store.evaluate_due_automations();
        });
        store.bootstrap(persisted);
        store.probe_agent_versions();
        if recovered_automation_runs {
            store.save_automations();
        }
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

    fn bootstrap(&self, persisted: persist::PersistedState) {
        let bots = self.bots_signal().with_untracked(|list| list.to_vec());
        let mut migrated_bot_sessions: HashMap<u64, Vec<RestoredSession>> = HashMap::new();
        for workspace in persisted.workspaces {
            let icon = WorkspaceIcon::from_persisted(workspace.icon.as_deref());
            let last_selection = workspace.last_selection.clone();
            let mut sessions = Vec::new();
            for session in workspace
                .sessions
                .into_iter()
                .filter(|session| !session.is_empty())
            {
                let restored = restored_session(session);
                if workspace.bot_owner.is_none()
                    && let Some(bot_id) = restored.bot_id
                    && bots.iter().any(|bot| bot.id == bot_id)
                {
                    migrated_bot_sessions
                        .entry(bot_id)
                        .or_default()
                        .push(restored);
                    continue;
                }
                sessions.push(restored);
            }
            if let Some(bot_owner) = workspace.bot_owner {
                if let Some(bot) = bots.iter().find(|bot| bot.id == bot_owner) {
                    let path = self.bot_effective_cwd(bot);
                    let _ = std::fs::create_dir_all(&path);
                    self.push_workspace(
                        path,
                        sessions,
                        false,
                        icon,
                        Some(bot.name.clone()),
                        true,
                        Some(bot_owner),
                        None,
                    );
                } else {
                    // Keep sessions from a hidden workspace whose bot is gone
                    // (for example after a corrupt bots.json) visible instead of
                    // dropping them on the next state save.
                    self.push_workspace(
                        PathBuf::from(&workspace.path),
                        sessions,
                        false,
                        icon,
                        workspace.name,
                        workspace.collapsed,
                        None,
                        last_selection,
                    );
                }
            } else {
                let path = PathBuf::from(&workspace.path);
                if !path.is_dir() {
                    continue;
                }
                self.push_workspace(
                    path,
                    sessions,
                    false,
                    icon,
                    workspace.name,
                    workspace.collapsed,
                    None,
                    last_selection,
                );
            }
        }
        for bot in &bots {
            let Some(workspace) = self.sync_bot_workspace(bot.id) else {
                continue;
            };
            let Some(migrated) = migrated_bot_sessions.remove(&bot.id) else {
                continue;
            };
            let path = PathBuf::from(workspace.path.get_untracked().as_ref());
            let mut has_home = workspace.sessions.with_untracked(|entries| {
                entries.iter().any(|entry| {
                    entry
                        .model
                        .meta
                        .with_untracked(|meta| meta.bot_home && !meta.archived)
                })
            });
            for session in migrated {
                if session.bot_home {
                    if has_home {
                        continue;
                    }
                    has_home = true;
                }
                let entry = self.create_session_entry(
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
                    session.context_tokens,
                    session.context_window,
                    session.pinned,
                    session.archived,
                    false,
                );
                entry
                    .model
                    .meta
                    .update(|meta| meta.model_log = session.model_log);
                if session.bot_id.is_some() || session.bot_home {
                    entry.model.meta.update(|meta| {
                        meta.bot_id = session.bot_id;
                        meta.bot_home = session.bot_home;
                    });
                }
                workspace.sessions.update(|list| list.push(entry));
            }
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
            if workspace.bot_owner.is_none() {
                self.schedule_icon_discovery(workspace);
            }
        }
    }

    pub fn workspaces_signal(&self) -> Signal<Vec<WorkspaceModel>> {
        self.inner.with(|i| i.workspaces)
    }

    pub(super) fn active_workspace_signal(&self) -> Signal<Option<usize>> {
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
            i.image_preview.set_silent(Some(ImagePreview {
                src: src.into(),
                alt: alt.into(),
            }))
        });
    }

    /// Close the full-window image viewer.
    pub fn close_image_preview(&self) {
        self.inner.with(|i| i.image_preview.set_silent(None));
    }

    pub fn session_model(&self, id: SessionId) -> Option<SessionModel> {
        self.inner.with(|i| i.runtime.get(&id).map(|rt| rt.model))
    }
}
