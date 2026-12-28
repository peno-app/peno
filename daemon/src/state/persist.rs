//! `state.json`: persists workspaces and their sessions (Claude Code session ids).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::agent::events::{EffortOption, ModelInfo};

pub const STATE_FILE: &str = "state.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PersistedState {
    #[serde(default)]
    pub workspaces: Vec<PersistedWorkspace>,
    #[serde(default)]
    pub active_workspace: Option<usize>,
    /// Agent provider names disabled in Settings (e.g. `["pi"]`).
    #[serde(default)]
    pub disabled_agents: Vec<String>,
    /// Preferred agent provider for new sessions (e.g. `"pi"`).
    #[serde(default)]
    pub default_agent: Option<String>,
    /// Preferred model per agent provider for new sessions
    /// (keyed by provider name, e.g. `{"pi": {...}}`).
    #[serde(default)]
    pub default_models: BTreeMap<String, ModelInfo>,
    /// Preferred permission mode per agent provider for new sessions.
    #[serde(default)]
    pub default_permission_modes: BTreeMap<String, String>,
    /// Per-agent launch command and environment overrides, keyed by provider name.
    #[serde(default)]
    pub agent_launch: BTreeMap<String, PersistedAgentLaunch>,
    /// Last listed model catalogs per provider, keyed by provider name.
    #[serde(default)]
    pub agent_model_catalogs: BTreeMap<String, PersistedModelCatalog>,
    /// Appearance preference: `"system"`, `"light"` or `"dark"`
    /// (`None`: follow the system).
    #[serde(default)]
    pub theme: Option<String>,
    /// Interface language: `"auto"`, `"en"` or `"zh"`
    /// (`None`: follow the system).
    #[serde(default)]
    pub language: Option<String>,
    /// Whether to refine seed titles once after the first completed turn.
    /// Absent or false keeps automatic model calls off.
    #[serde(default)]
    pub auto_title_summary: Option<bool>,
    /// Default delivery for messages sent while a turn is running:
    /// `"queue"` (absent) or `"steer"`.
    #[serde(default)]
    pub follow_up_behavior: Option<String>,
    /// Whether to prevent idle system sleep for phone remote control.
    /// Absent or false leaves the host's sleep behavior untouched.
    #[serde(default)]
    pub prevent_sleep: Option<bool>,
    /// Whether the daemon listens for LAN direct phone connections.
    /// Absent or false keeps the listener and mDNS advertisement off.
    #[serde(default)]
    pub lan_access: Option<bool>,
    /// Explicit HTTP proxy URL for usage requests and agent processes.
    /// Absent or empty keeps inherited proxy environment behavior.
    #[serde(default)]
    pub http_proxy: Option<String>,
    /// Comma-separated hosts that bypass `http_proxy`.
    #[serde(default)]
    pub http_proxy_bypass: Option<String>,
    /// Providers whose usage is requested and shown. Absent follows the enabled
    /// agents; an explicit list (including empty) overrides that default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quota_providers: Option<Vec<String>>,
    /// Sidebar width in points; absent uses the default width.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar_width: Option<f32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PersistedAgentLaunch {
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub arguments: String,
    #[serde(default)]
    pub env: String,
    #[serde(default)]
    pub effort: String,
}

/// Cached model catalog format revision; bump when cached fields need re-probing.
pub(super) const MODEL_CATALOG_SCHEMA_VERSION: u32 = 2;

/// Cached model catalog for one provider; refreshed in the background when
/// stale, reused instantly on the next app start.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct PersistedModelCatalog {
    #[serde(default)]
    pub schema_version: u32,
    #[serde(default)]
    pub models: Vec<ModelInfo>,
    #[serde(default)]
    pub efforts: Vec<EffortOption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort_config_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort_selected: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub effort_allow_default: bool,
    /// Per-model effort choices collected by lazy model probes, keyed by
    /// `ModelInfo::key`; `None` entries mean the probe failed and may retry.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub model_efforts: HashMap<String, Option<Vec<EffortOption>>>,
    #[serde(default)]
    pub fetched_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_stamp: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PersistedWorkspace {
    pub path: String,
    /// Bot that owns this hidden home workspace, when it belongs to a bot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_owner: Option<u64>,
    /// Saved sessions for this workspace, most recently opened first.
    #[serde(default)]
    pub sessions: Vec<PersistedSession>,
    /// Workspace icon: `"builtin:<id>"` or `"file:<path>"`; absent for the
    /// default folder icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Custom workspace name; absent when the folder name is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Whether the workspace's session list is collapsed.
    #[serde(default, skip_serializing_if = "is_false")]
    pub collapsed: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// One saved session. Old state files stored bare ids (Claude Code);
/// new entries also record which provider owns the session id.
// Kept inline so persisted JSON construction and field access stay direct.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum PersistedSession {
    Legacy(String),
    Detailed {
        provider: Option<String>,
        id: String,
        /// Session title; absent when only the provider-derived title is known.
        #[serde(default)]
        title: Option<String>,
        /// Where `title` came from: `"auto"` or `"user"`; legacy entries with a
        /// title and no source are user-renamed titles.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title_source: Option<String>,
        /// Automation stage of an automatic title: `"seed"` or `"refined"`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title_stage: Option<String>,
        /// Last activity time (Unix milliseconds); 0 when unknown.
        #[serde(default)]
        updated_at: u64,
        /// Selected (or provider-reported) model, restored after restart.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<ModelInfo>,
        /// Selected reasoning/thinking effort id (e.g. "high"), restored after restart.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        effort: Option<String>,
        /// Last effective reasoning effort per model in this session, keyed by
        /// `<provider>:<model key>`; `null` records the model's default effort.
        #[serde(default, skip_serializing_if = "HashMap::is_empty")]
        effort_by_model: HashMap<String, Option<String>>,
        /// Selected permission mode (`"ask"` or `"full-access"`), restored after restart.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        permission_mode: Option<String>,
        /// Context tokens used by the latest turn, restored after restart.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        context_tokens: Option<u64>,
        /// Context window of the session's model, restored after restart.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        context_window: Option<u64>,
        /// Pinned to the top of session lists.
        #[serde(default, skip_serializing_if = "is_false")]
        pinned: bool,
        /// Hidden from the active session list.
        #[serde(default, skip_serializing_if = "is_false")]
        archived: bool,
        /// Automation that created this session, when started by one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        automation_id: Option<u64>,
        /// Bot this session belongs to, when it is a bot chat.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bot_id: Option<u64>,
        /// Whether this is the bot's Home chat.
        #[serde(default, skip_serializing_if = "is_false")]
        bot_home: bool,
        /// Cached one-line preview of the latest message for phone lists.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preview: Option<String>,
    },
}

impl PersistedSession {
    pub fn new(provider: &str, id: impl Into<String>) -> Self {
        PersistedSession::Detailed {
            provider: Some(provider.to_owned()),
            id: id.into(),
            title: None,
            title_source: None,
            title_stage: None,
            updated_at: 0,
            model: None,
            effort: None,
            effort_by_model: HashMap::new(),
            permission_mode: None,
            context_tokens: None,
            context_window: None,
            pinned: false,
            archived: false,
            automation_id: None,
            bot_id: None,
            bot_home: false,
            preview: None,
        }
    }

    /// Set the saved title.
    pub fn with_title(mut self, title: Option<String>) -> Self {
        if let PersistedSession::Detailed { title: current, .. } = &mut self {
            *current = title;
        }
        self
    }

    /// Set where the saved title came from (`"auto"` or `"user"`).
    pub fn with_title_source(mut self, source: Option<String>) -> Self {
        if let PersistedSession::Detailed {
            title_source: current,
            ..
        } = &mut self
        {
            *current = source;
        }
        self
    }

    /// Set the automatic title stage (`"seed"` or `"refined"`).
    pub fn with_title_stage(mut self, stage: Option<String>) -> Self {
        if let PersistedSession::Detailed {
            title_stage: current,
            ..
        } = &mut self
        {
            *current = stage;
        }
        self
    }

    /// The saved session title, if any.
    pub fn title(&self) -> Option<&str> {
        match self {
            PersistedSession::Legacy(_) => None,
            PersistedSession::Detailed { title, .. } => title.as_deref(),
        }
    }

    /// The saved title source, if recorded.
    pub fn title_source(&self) -> Option<&str> {
        match self {
            PersistedSession::Legacy(_) => None,
            PersistedSession::Detailed { title_source, .. } => title_source.as_deref(),
        }
    }

    /// The saved title stage, if recorded.
    pub fn title_stage(&self) -> Option<&str> {
        match self {
            PersistedSession::Legacy(_) => None,
            PersistedSession::Detailed { title_stage, .. } => title_stage.as_deref(),
        }
    }

    pub fn with_updated_at(mut self, updated_at: u64) -> Self {
        if let PersistedSession::Detailed {
            updated_at: current,
            ..
        } = &mut self
        {
            *current = updated_at;
        }
        self
    }

    pub fn updated_at(&self) -> u64 {
        match self {
            PersistedSession::Legacy(_) => 0,
            PersistedSession::Detailed { updated_at, .. } => *updated_at,
        }
    }

    /// Set the saved model selection.
    pub fn with_model(mut self, model: Option<ModelInfo>) -> Self {
        if let PersistedSession::Detailed { model: current, .. } = &mut self {
            *current = model;
        }
        self
    }

    /// The saved model selection, if recorded.
    pub fn model(&self) -> Option<&ModelInfo> {
        match self {
            PersistedSession::Legacy(_) => None,
            PersistedSession::Detailed { model, .. } => model.as_ref(),
        }
    }

    /// Set the saved reasoning effort id.
    pub fn with_effort(mut self, effort: Option<String>) -> Self {
        if let PersistedSession::Detailed {
            effort: current, ..
        } = &mut self
        {
            *current = effort;
        }
        self
    }

    /// The saved reasoning effort id, if recorded.
    pub fn effort(&self) -> Option<&str> {
        match self {
            PersistedSession::Legacy(_) => None,
            PersistedSession::Detailed { effort, .. } => effort.as_deref(),
        }
    }

    /// Set the saved per-model reasoning effort map.
    pub fn with_effort_by_model(
        mut self,
        effort_by_model: HashMap<String, Option<String>>,
    ) -> Self {
        if let PersistedSession::Detailed {
            effort_by_model: current,
            ..
        } = &mut self
        {
            *current = effort_by_model;
        }
        self
    }

    /// The saved per-model reasoning effort map.
    pub fn effort_by_model(&self) -> HashMap<String, Option<String>> {
        match self {
            PersistedSession::Legacy(_) => HashMap::new(),
            PersistedSession::Detailed {
                effort_by_model, ..
            } => effort_by_model.clone(),
        }
    }

    pub fn with_pinned(mut self, pinned: bool) -> Self {
        if let PersistedSession::Detailed {
            pinned: current, ..
        } = &mut self
        {
            *current = pinned;
        }
        self
    }

    pub fn pinned(&self) -> bool {
        match self {
            PersistedSession::Legacy(_) => false,
            PersistedSession::Detailed { pinned, .. } => *pinned,
        }
    }

    pub fn with_archived(mut self, archived: bool) -> Self {
        if let PersistedSession::Detailed {
            archived: current, ..
        } = &mut self
        {
            *current = archived;
        }
        self
    }

    pub fn archived(&self) -> bool {
        match self {
            PersistedSession::Legacy(_) => false,
            PersistedSession::Detailed { archived, .. } => *archived,
        }
    }

    pub fn with_automation_id(mut self, automation_id: Option<u64>) -> Self {
        if let PersistedSession::Detailed {
            automation_id: current,
            ..
        } = &mut self
        {
            *current = automation_id;
        }
        self
    }

    pub fn automation_id(&self) -> Option<u64> {
        match self {
            PersistedSession::Legacy(_) => None,
            PersistedSession::Detailed { automation_id, .. } => *automation_id,
        }
    }

    pub fn with_bot_id(mut self, bot_id: Option<u64>) -> Self {
        if let PersistedSession::Detailed {
            bot_id: current, ..
        } = &mut self
        {
            *current = bot_id;
        }
        self
    }

    pub fn bot_id(&self) -> Option<u64> {
        match self {
            PersistedSession::Legacy(_) => None,
            PersistedSession::Detailed { bot_id, .. } => *bot_id,
        }
    }

    pub fn with_bot_home(mut self, bot_home: bool) -> Self {
        if let PersistedSession::Detailed {
            bot_home: current, ..
        } = &mut self
        {
            *current = bot_home;
        }
        self
    }

    pub fn bot_home(&self) -> bool {
        match self {
            PersistedSession::Legacy(_) => false,
            PersistedSession::Detailed { bot_home, .. } => *bot_home,
        }
    }

    pub fn with_preview(mut self, preview: Option<String>) -> Self {
        if let PersistedSession::Detailed {
            preview: current, ..
        } = &mut self
        {
            *current = preview;
        }
        self
    }

    pub fn preview(&self) -> Option<&str> {
        match self {
            PersistedSession::Legacy(_) => None,
            PersistedSession::Detailed { preview, .. } => preview.as_deref(),
        }
    }

    /// Set the saved permission mode.
    pub fn with_permission_mode(mut self, permission_mode: Option<String>) -> Self {
        if let PersistedSession::Detailed {
            permission_mode: current,
            ..
        } = &mut self
        {
            *current = permission_mode;
        }
        self
    }

    /// The saved permission mode, if recorded.
    pub fn permission_mode(&self) -> Option<&str> {
        match self {
            PersistedSession::Legacy(_) => None,
            PersistedSession::Detailed {
                permission_mode, ..
            } => permission_mode.as_deref(),
        }
    }

    /// Set the saved context token count and window.
    pub fn with_context_usage(
        mut self,
        context_tokens: Option<u64>,
        context_window: Option<u64>,
    ) -> Self {
        if let PersistedSession::Detailed {
            context_tokens: tokens,
            context_window: window,
            ..
        } = &mut self
        {
            *tokens = context_tokens;
            *window = context_window;
        }
        self
    }

    /// Context tokens used by the latest saved turn, if recorded.
    pub fn context_tokens(&self) -> Option<u64> {
        match self {
            PersistedSession::Legacy(_) => None,
            PersistedSession::Detailed { context_tokens, .. } => *context_tokens,
        }
    }

    /// Context window of the saved session's model, if recorded.
    pub fn context_window(&self) -> Option<u64> {
        match self {
            PersistedSession::Legacy(_) => None,
            PersistedSession::Detailed { context_window, .. } => *context_window,
        }
    }

    pub fn id(&self) -> &str {
        match self {
            PersistedSession::Legacy(id) => id,
            PersistedSession::Detailed { id, .. } => id,
        }
    }

    pub fn provider_name(&self) -> Option<&str> {
        match self {
            PersistedSession::Legacy(_) => None,
            PersistedSession::Detailed { provider, .. } => provider.as_deref(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.id().is_empty()
    }
}

/// Path to the state file inside the app data directory.
pub fn state_file(dir: &Path) -> PathBuf {
    dir.join(STATE_FILE)
}

/// Load state; returns the default when the file is missing or corrupt.
/// Corrupt files are moved aside to `state.json.corrupt` first so a later save
/// never silently overwrites them.
pub fn load_from(dir: &Path) -> PersistedState {
    let path = state_file(dir);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return PersistedState::default();
    };
    match serde_json::from_str(&text) {
        Ok(state) => state,
        Err(error) => {
            log::warn!("Failed to parse {}: {error}", path.display());
            if let Err(backup_error) = crate::link_state::backup_corrupt_file(&path) {
                log::warn!(
                    "Failed to back up corrupt {}: {backup_error}",
                    path.display()
                );
            }
            PersistedState::default()
        }
    }
}

/// Save compact state using a private, atomic replacement.
pub fn save_to(dir: &Path, state: &PersistedState) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(state)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    crate::private_file::write(&state_file(dir), &bytes)
}

/// Coalesce bursts of state mutations before writing.
pub(crate) const SAVE_DEBOUNCE: Duration = Duration::from_millis(80);

struct WriterState {
    pending: Option<PersistedState>,
    writing: bool,
    stop: bool,
    last_error: Option<String>,
    writes: u64,
}

/// Background writer that owns only the latest pending state. Bursts replace
/// older queued states instead of serializing or writing every intermediate one.
pub(crate) struct PersistWriter {
    dir: PathBuf,
    shared: Arc<(Mutex<WriterState>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}

impl PersistWriter {
    pub(crate) fn start(dir: PathBuf) -> Self {
        let shared = Arc::new((
            Mutex::new(WriterState {
                pending: None,
                writing: false,
                stop: false,
                last_error: None,
                writes: 0,
            }),
            Condvar::new(),
        ));
        let background = shared.clone();
        let thread_dir = dir.clone();
        let thread = std::thread::Builder::new()
            .name("peno-persist".to_owned())
            .spawn(move || writer_loop(&thread_dir, &background))
            .ok();
        Self {
            dir,
            shared,
            thread,
        }
    }

    pub(crate) fn submit(&self, state: PersistedState) {
        if self.thread.is_none() {
            let result = save_to(&self.dir, &state);
            self.record_result(result);
            return;
        }
        let (lock, condvar) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            guard.pending = Some(state);
            condvar.notify_one();
        }
    }

    pub(crate) fn last_error(&self) -> Option<String> {
        let (lock, _) = &*self.shared;
        lock.lock().ok().and_then(|guard| guard.last_error.clone())
    }

    #[cfg(test)]
    pub(crate) fn writes(&self) -> u64 {
        let (lock, _) = &*self.shared;
        lock.lock().map(|guard| guard.writes).unwrap_or(0)
    }

    /// Wait until everything submitted so far has been written. Used on daemon
    /// shutdown and by deterministic tests.
    pub(crate) fn flush(&self) {
        let (lock, condvar) = &*self.shared;
        let Ok(mut guard) = lock.lock() else {
            return;
        };
        while guard.pending.is_some() || guard.writing {
            guard = match condvar.wait(guard) {
                Ok(guard) => guard,
                Err(_) => return,
            };
        }
    }

    fn record_result(&self, result: std::io::Result<()>) {
        let (lock, condvar) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            match result {
                Ok(()) => {
                    guard.writes += 1;
                    guard.last_error = None;
                }
                Err(error) => {
                    let message = error.to_string();
                    log::warn!("Failed to save state.json: {message}");
                    guard.last_error = Some(message);
                }
            }
            condvar.notify_all();
        }
    }
}

fn writer_loop(dir: &Path, shared: &Arc<(Mutex<WriterState>, Condvar)>) {
    let (lock, condvar) = &**shared;
    loop {
        let state = {
            let Ok(mut guard) = lock.lock() else {
                return;
            };
            while guard.pending.is_none() && !guard.stop {
                guard = match condvar.wait(guard) {
                    Ok(guard) => guard,
                    Err(_) => return,
                };
            }
            if guard.stop && guard.pending.is_none() {
                return;
            }
            guard.writing = true;
            match guard.pending.take() {
                Some(state) => state,
                None => {
                    guard.writing = false;
                    continue;
                }
            }
        };
        let result = save_to(dir, &state);
        if let Ok(mut guard) = lock.lock() {
            guard.writing = false;
            match result {
                Ok(()) => {
                    guard.writes += 1;
                    guard.last_error = None;
                }
                Err(error) => {
                    let message = error.to_string();
                    log::warn!("Failed to save state.json: {message}");
                    guard.last_error = Some(message);
                }
            }
            condvar.notify_all();
        }
    }
}

impl Drop for PersistWriter {
    fn drop(&mut self) {
        let (lock, condvar) = &*self.shared;
        if let Ok(mut guard) = lock.lock() {
            guard.stop = true;
            condvar.notify_all();
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

use super::{Store, TitleSource};

impl Store {
    /// Mark state as dirty. The engine tick flushes after [`SAVE_DEBOUNCE`],
    /// so bursts collapse into one state build and one background write.
    pub(super) fn save_state(&self) {
        self.inner.with(|i| {
            if i.data_dir.is_none() {
                return;
            }
            i.save_pending = true;
            i.save_deadline = Some(Instant::now() + SAVE_DEBOUNCE);
        });
    }

    pub(crate) fn flush_pending_save_if_due(&self) {
        let due = self.inner.with(|i| {
            i.save_pending
                && i.save_deadline
                    .is_some_and(|deadline| Instant::now() >= deadline)
        });
        if due {
            self.flush_pending_save();
        }
    }

    pub(crate) fn flush_pending_save(&self) {
        let pending = self.inner.with(|i| {
            let pending = i.save_pending;
            i.save_pending = false;
            i.save_deadline = None;
            pending
        });
        if !pending {
            return;
        }
        let Some(state) = self.persisted_state() else {
            return;
        };
        self.inner.with(|i| {
            if let Some(writer) = i.persist.as_ref() {
                writer.submit(state);
            }
        });
    }

    /// Final synchronous-equivalent flush for daemon shutdown: builds once,
    /// submits to the writer and waits for it to hit disk.
    pub(crate) fn flush_pending_save_on_shutdown(&self) {
        let pending = self.inner.with(|i| {
            let pending = i.save_pending;
            i.save_pending = false;
            i.save_deadline = None;
            pending
        });
        if !pending {
            return;
        }
        let Some(state) = self.persisted_state() else {
            return;
        };
        self.inner.with(|i| {
            if let Some(writer) = i.persist.as_ref() {
                writer.submit(state);
                writer.flush();
            }
        });
    }

    fn persisted_state(&self) -> Option<PersistedState> {
        let dir = self.inner.with(|i| i.data_dir.clone());
        dir.as_ref()?;
        Some(self.inner.with(|i| {
            let workspaces = i.workspaces.with_untracked(|list| {
                list.iter()
                    .map(|workspace| {
                        let sessions =
                            workspace.sessions.with_untracked(|entries| {
                                entries
                                    .iter()
                                    .filter_map(|entry| {
                                        let effort = entry
                                            .model
                                            .effort
                                            .with_untracked(|state| state.selected.clone());
                                        let effort_by_model = entry
                                            .model
                                            .effort_by_model
                                            .with_untracked(|efforts| efforts.clone());
                                        entry.model.meta.with_untracked(|meta| {
                                            if meta.draft {
                                                return None;
                                            }
                                            meta.session_id.clone().map(|id| {
                                                let titled =
                                                    meta.title_source != TitleSource::Default;
                                                PersistedSession::new(meta.provider.as_str(), id)
                                                    .with_title(titled.then(|| meta.title.clone()))
                                                    .with_title_source(titled.then(|| {
                                                        meta.title_source.as_str().to_owned()
                                                    }))
                                                    .with_title_stage(titled.then(|| {
                                                        meta.title_stage.as_str().to_owned()
                                                    }))
                                                    .with_updated_at(meta.updated_at)
                                                    .with_model(meta.model.clone())
                                                    .with_effort(effort)
                                                    .with_effort_by_model(effort_by_model)
                                                    .with_permission_mode(Some(
                                                        meta.permission_mode.as_str().to_owned(),
                                                    ))
                                                    .with_context_usage(
                                                        meta.context_tokens,
                                                        meta.context_window,
                                                    )
                                                    .with_pinned(meta.pinned)
                                                    .with_archived(meta.archived)
                                                    .with_automation_id(meta.automation_id)
                                                    .with_bot_id(meta.bot_id)
                                                    .with_bot_home(meta.bot_home)
                                                    .with_preview(meta.last_message_preview.clone())
                                            })
                                        })
                                    })
                                    .collect()
                            });
                        PersistedWorkspace {
                            path: workspace.path.with_untracked(|p| p.to_string()),
                            bot_owner: workspace.bot_owner,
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
            let default_permission_modes = i.default_permission_modes.with_untracked(|modes| {
                modes
                    .iter()
                    .map(|(kind, mode)| (kind.as_str().to_owned(), mode.as_str().to_owned()))
                    .collect()
            });
            let agent_launch = i.agent_launch.with_untracked(|configs| {
                configs
                    .iter()
                    .filter(|(_, config)| config.is_configured())
                    .map(|(kind, config)| {
                        (
                            kind.as_str().to_owned(),
                            PersistedAgentLaunch {
                                command: config.command.clone(),
                                arguments: config.arguments.clone(),
                                env: config.env.clone(),
                                effort: config.effort.clone(),
                            },
                        )
                    })
                    .collect()
            });
            let agent_model_catalogs = i.agent_models.with_untracked(|catalogs| {
                catalogs
                    .iter()
                    .filter(|(_, catalog)| catalog.loaded && !catalog.models.is_empty())
                    .map(|(kind, catalog)| {
                        (
                            kind.as_str().to_owned(),
                            PersistedModelCatalog {
                                schema_version: MODEL_CATALOG_SCHEMA_VERSION,
                                models: catalog.models.clone(),
                                efforts: catalog.efforts.clone(),
                                effort_config_id: catalog.effort_config_id.clone(),
                                effort_selected: catalog.effort_selected.clone(),
                                effort_allow_default: catalog.effort_allow_default,
                                model_efforts: catalog.model_efforts.clone(),
                                fetched_at: catalog.fetched_at.unwrap_or(0),
                                input_stamp: catalog.input_stamp.clone(),
                                cli_version: catalog.cli_version.clone(),
                            },
                        )
                    })
                    .collect()
            });
            let theme = Some(i.theme.with_untracked(|value| *value).as_str().to_owned());
            let language = Some(
                i.language
                    .with_untracked(|value| *value)
                    .as_str()
                    .to_owned(),
            );
            let auto_title_summary = Some(i.auto_title_summary.with_untracked(|value| *value));
            let follow_up_behavior = Some(
                i.follow_up_behavior
                    .with_untracked(|value| *value)
                    .as_str()
                    .to_owned(),
            );
            let prevent_sleep = Some(i.prevent_sleep.with_untracked(|value| *value));
            let lan_access = Some(i.lan_access.with_untracked(|value| *value));
            let http_proxy = Some(i.http_proxy.with_untracked(|value| value.clone()));
            let http_proxy_bypass = Some(i.http_proxy_bypass.with_untracked(|value| value.clone()));
            let quota_providers = i.quota_providers.with_untracked(|value| {
                value.as_ref().map(|providers| {
                    providers
                        .iter()
                        .map(|provider| provider.as_str().to_owned())
                        .collect()
                })
            });
            let sidebar_width = Some(i.sidebar_width.with_untracked(|value| *value));
            PersistedState {
                workspaces,
                active_workspace,
                disabled_agents,
                default_agent,
                default_models,
                default_permission_modes,
                agent_launch,
                agent_model_catalogs,
                theme,
                language,
                auto_title_summary,
                follow_up_behavior,
                prevent_sleep,
                lan_access,
                http_proxy,
                http_proxy_bypass,
                quota_providers,
                sidebar_width,
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_writer_coalesces_bursts_and_surfaces_write_errors() {
        let dir = tempfile::tempdir().unwrap();
        let writer = PersistWriter::start(dir.path().to_path_buf());
        let mut last = PersistedState::default();
        for width in [1.0_f32, 2.0, 3.0] {
            last.sidebar_width = Some(width);
            writer.submit(last.clone());
        }
        writer.flush();
        assert_eq!(load_from(dir.path()).sidebar_width, Some(3.0));
        assert!((1..=3).contains(&writer.writes()));
        assert_eq!(writer.last_error(), None);

        // A broken destination must not stay silent: the error is recorded for snapshots.
        let broken = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(state_file(broken.path())).unwrap();
        let broken_writer = PersistWriter::start(broken.path().to_path_buf());
        broken_writer.submit(PersistedState::default());
        broken_writer.flush();
        assert!(
            broken_writer
                .last_error()
                .is_some_and(|error| !error.is_empty())
        );
    }

    #[test]
    fn round_trips_state() {
        let dir = std::env::temp_dir().join(format!("nsh-peno-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let state = PersistedState {
            workspaces: vec![PersistedWorkspace {
                path: "/example/project".into(),
                bot_owner: None,
                sessions: vec![
                    PersistedSession::new("claude", "s1")
                        .with_title(Some("Chat".into()))
                        .with_title_source(Some("user".into()))
                        .with_title_stage(Some("refined".into()))
                        .with_updated_at(1234)
                        .with_model(Some(crate::agent::events::ModelInfo {
                            id: "sonnet".into(),
                            provider: None,
                            name: "Sonnet".into(),
                            resolved: Some("claude-sonnet-4-5".into()),
                            context_window: Some(200_000),
                            credit_multiplier: Some("0.30x".into()),
                            reasoning_efforts: Vec::new(),
                            default_effort: None,
                            is_default: false,
                        }))
                        .with_effort(Some("high".into()))
                        .with_effort_by_model(HashMap::from([
                            ("claude:sonnet".into(), Some("high".into())),
                            ("claude:haiku".into(), None),
                        ]))
                        .with_permission_mode(Some("full-access".into()))
                        .with_context_usage(Some(12_500), Some(200_000))
                        .with_preview(Some("Latest update".into())),
                    PersistedSession::new("pi", "s2"),
                ],
                icon: Some("builtin:rocket".into()),
                name: Some("Project".into()),
                collapsed: true,
            }],
            active_workspace: Some(0),
            disabled_agents: vec!["pi".into()],
            default_agent: Some("codex".into()),
            default_models: BTreeMap::from([(
                "codex".into(),
                crate::agent::events::ModelInfo {
                    id: "gpt-x".into(),
                    provider: None,
                    name: "GPT X".into(),
                    resolved: None,
                    context_window: Some(128_000),
                    credit_multiplier: None,
                    reasoning_efforts: Vec::new(),
                    default_effort: None,
                    is_default: false,
                },
            )]),
            default_permission_modes: BTreeMap::from([("codex".into(), "full-access".into())]),
            agent_launch: BTreeMap::from([(
                "antigravity".into(),
                PersistedAgentLaunch {
                    command: "wrapper --profile work".into(),
                    arguments: "--model test".into(),
                    env: "GEMINI_API_KEY=test".into(),
                    effort: "high".into(),
                },
            )]),
            agent_model_catalogs: BTreeMap::from([(
                "antigravity".into(),
                PersistedModelCatalog {
                    schema_version: MODEL_CATALOG_SCHEMA_VERSION,
                    models: vec![crate::agent::events::ModelInfo {
                        id: "gemini-4-neon".into(),
                        provider: None,
                        name: "Gemini 4 Neon".into(),
                        resolved: None,
                        context_window: Some(1_000_000),
                        credit_multiplier: None,
                        reasoning_efforts: Vec::new(),
                        default_effort: None,
                        is_default: false,
                    }],
                    efforts: vec![EffortOption {
                        id: "high".into(),
                        label: "High".into(),
                    }],
                    effort_config_id: Some("thinking_level".into()),
                    effort_selected: Some("medium".into()),
                    effort_allow_default: false,
                    model_efforts: HashMap::from([(
                        "antigravity:gemini-4-neon".into(),
                        Some(vec![EffortOption {
                            id: "high".into(),
                            label: "High".into(),
                        }]),
                    )]),
                    fetched_at: 1_700_000_000_000,
                    input_stamp: Some("stamp".into()),
                    cli_version: Some("agy 1.4.3".into()),
                },
            )]),
            theme: Some("dark".into()),
            language: Some("zh".into()),
            auto_title_summary: Some(true),
            follow_up_behavior: Some("steer".into()),
            prevent_sleep: Some(true),
            lan_access: Some(true),
            http_proxy: Some("http://127.0.0.1:7890".into()),
            http_proxy_bypass: Some("*.internal".into()),
            quota_providers: Some(vec!["claude".into(), "codex".into()]),
            sidebar_width: Some(360.0),
        };
        save_to(&dir, &state).unwrap();
        assert_eq!(load_from(&dir), state);
        // Legacy state files (bare id strings) still load.
        std::fs::write(
            state_file(&dir),
            r#"{"workspaces":[{"path":"/p","sessions":["old-id"]}],"active_workspace":null}"#,
        )
        .unwrap();
        let legacy = load_from(&dir);
        assert_eq!(legacy.workspaces[0].sessions.len(), 1);
        assert_eq!(
            state.workspaces[0].sessions[0].preview(),
            Some("Latest update")
        );
        assert!(legacy.disabled_agents.is_empty());
        assert_eq!(legacy.auto_title_summary, None);
        assert_eq!(legacy.follow_up_behavior, None);
        assert_eq!(legacy.prevent_sleep, None);
        assert_eq!(legacy.lan_access, None);
        assert_eq!(legacy.http_proxy, None);
        assert_eq!(legacy.http_proxy_bypass, None);
        assert_eq!(legacy.quota_providers, None);
        assert_eq!(legacy.workspaces[0].sessions[0].id(), "old-id");
        assert_eq!(legacy.workspaces[0].sessions[0].provider_name(), None);
        assert_eq!(legacy.workspaces[0].sessions[0].title(), None);
        assert_eq!(legacy.workspaces[0].sessions[0].title_source(), None);
        assert_eq!(legacy.workspaces[0].sessions[0].model(), None);
        assert_eq!(legacy.workspaces[0].sessions[0].effort(), None);
        assert!(
            legacy.workspaces[0].sessions[0]
                .effort_by_model()
                .is_empty()
        );
        assert_eq!(legacy.workspaces[0].sessions[0].permission_mode(), None);
        assert_eq!(legacy.workspaces[0].sessions[0].context_tokens(), None);
        assert_eq!(legacy.workspaces[0].sessions[0].context_window(), None);
        assert_eq!(legacy.default_agent, None);
        assert!(legacy.default_models.is_empty());
        assert!(legacy.default_permission_modes.is_empty());
        assert!(legacy.agent_launch.is_empty());
        assert!(legacy.agent_model_catalogs.is_empty());
        assert_eq!(legacy.sidebar_width, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_or_broken_file_is_default() {
        let dir = std::env::temp_dir().join(format!("nsh-peno-broken-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load_from(&dir), PersistedState::default());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(state_file(&dir), "{not json").unwrap();
        assert_eq!(load_from(&dir), PersistedState::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn saved_state_is_0600_even_over_preexisting_temp_and_compact() {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path()).unwrap();
        let temp = dir.path().join("state.json.tmp");
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o644)
            .open(&temp)
            .unwrap();
        std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o644)).unwrap();

        let state = PersistedState {
            language: Some("zh".into()),
            ..PersistedState::default()
        };
        save_to(dir.path(), &state).unwrap();
        let mode = std::fs::metadata(state_file(dir.path()))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "state.json must be private before rename");
        let text = std::fs::read_to_string(state_file(dir.path())).unwrap();
        assert!(!text.contains('\n'), "state.json should use compact JSON");
        assert_eq!(load_from(dir.path()), state);
    }

    #[test]
    fn corrupt_state_is_backed_up_before_default_return() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path()).unwrap();
        let corrupt = "{corrupt state json";
        std::fs::write(state_file(dir.path()), corrupt).unwrap();

        assert_eq!(load_from(dir.path()), PersistedState::default());
        let backup = dir.path().join("state.json.corrupt");
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), corrupt);

        // A later fresh save must succeed and never overwrite the corrupt backup.
        save_to(dir.path(), &PersistedState::default()).unwrap();
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), corrupt);
        assert_eq!(load_from(dir.path()), PersistedState::default());
    }
}
