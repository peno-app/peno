use serde::{Deserialize, Serialize};

use crate::agent::events::{EffortOption, ModelInfo};
use crate::state::SessionSelection;
use crate::state::model_log::ModelLog;
use std::collections::{BTreeMap, HashMap};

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
    /// Whether new sessions reuse the last selection; absent keeps it on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remember_last_used: Option<bool>,
    /// Last agent used for a new session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_agent: Option<String>,
    /// Last model used per agent provider.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub last_models: BTreeMap<String, ModelInfo>,
    /// Last reasoning effort used per agent provider.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub last_efforts: BTreeMap<String, String>,
    /// Last permission mode used per agent provider.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub last_permission_modes: BTreeMap<String, String>,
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
pub(crate) const MODEL_CATALOG_SCHEMA_VERSION: u32 = 3;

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
    /// Last agent/model selection made in this workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_selection: Option<SessionSelection>,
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
        /// Model-switch dividers, which provider transcripts do not record.
        #[serde(default, skip_serializing_if = "ModelLog::is_empty")]
        model_log: ModelLog,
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
            model_log: ModelLog::default(),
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

    pub fn with_model_log(mut self, log: ModelLog) -> Self {
        if let PersistedSession::Detailed { model_log, .. } = &mut self {
            *model_log = log;
        }
        self
    }

    pub fn model_log(&self) -> ModelLog {
        match self {
            PersistedSession::Legacy(_) => ModelLog::default(),
            PersistedSession::Detailed { model_log, .. } => model_log.clone(),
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
