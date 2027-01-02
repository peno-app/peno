//! Serializable snapshots of authoritative daemon state for local clients.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::agent::events::{EffortState, ModelInfo, PermissionMode, SlashCommand};
use crate::agent::provider::{LaunchConfig, ProviderKind};
use crate::agent::reducer::{ItemId, NoticeTone, ToolItem, TurnSummary};
use crate::quota::ProviderQuota;
use crate::state::automations::{Automation, AutomationRun};
use crate::state::bots::Bot;
use crate::state::git::GitCheckout;
use crate::state::types::{
    AgentModelCatalog, AgentStatus, FollowUpBehavior, PendingPermission, QueuedPromptSnapshot,
    SessionMeta, SessionStats,
};
use crate::state::{SessionId, SessionSelection};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StateSnapshot {
    pub workspaces: Vec<WorkspaceSnapshot>,
    pub active_workspace: Option<usize>,
    pub sessions: Vec<SessionSnapshot>,
    pub agents: Vec<AgentStatus>,
    pub default_agent: Option<ProviderKind>,
    pub default_models: Vec<(ProviderKind, ModelInfo)>,
    #[serde(default)]
    pub default_permission_modes: Vec<(ProviderKind, PermissionMode)>,
    /// Whether new sessions reuse the last selection.
    #[serde(default)]
    pub remember_last_used: bool,
    pub agent_launch: Vec<(ProviderKind, LaunchConfig)>,
    pub agent_models: Vec<(ProviderKind, AgentModelCatalog)>,
    pub automations: Vec<Automation>,
    pub automation_runs: Vec<AutomationRun>,
    pub bots: Vec<Bot>,
    pub theme: String,
    pub language: String,
    pub auto_title_summary: bool,
    /// Older daemons omit this field; absent means off.
    #[serde(default)]
    pub prevent_sleep: bool,
    /// Whether the daemon accepts LAN direct phone connections.
    #[serde(default)]
    pub lan_access: bool,
    /// Explicit HTTP proxy URL; absent or empty keeps inherited env behavior.
    #[serde(default)]
    pub http_proxy: String,
    /// Comma-separated hosts that bypass `http_proxy`.
    #[serde(default)]
    pub http_proxy_bypass: String,
    #[serde(default)]
    pub quotas: Vec<ProviderQuota>,
    /// Account discovery can be running before the first card is available.
    #[serde(default)]
    pub quota_refreshing: bool,
    /// Providers selected for usage checks, including those without an account.
    #[serde(default)]
    pub quota_enabled_providers: Vec<String>,
    /// Last background state.json write error, when persistence is failing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persist_error: Option<String>,
    pub sidebar_width: f32,
    #[serde(default)]
    pub follow_up_behavior: FollowUpBehavior,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSnapshot {
    pub id: u64,
    pub path: String,
    pub bot_owner: Option<u64>,
    pub sessions: Vec<SessionId>,
    pub active: Option<SessionId>,
    pub git: Option<GitCheckout>,
    pub icon: Option<String>,
    pub name: Option<String>,
    pub collapsed: bool,
    /// Last selection remembered for this workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_selection: Option<SessionSelection>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionSnapshot {
    pub id: SessionId,
    pub meta: SessionMeta,
    pub items: Vec<ItemSnapshot>,
    pub permission: Option<PendingPermission>,
    pub attention: bool,
    pub models: Vec<ModelInfo>,
    pub models_loaded: bool,
    pub permission_modes: Vec<PermissionMode>,
    pub slash_commands: Vec<SlashCommand>,
    pub stats: SessionStats,
    pub effort: EffortState,
    /// Last effective reasoning effort per model in this session, keyed by
    /// `<provider>:<model key>`.
    #[serde(default)]
    pub effort_by_model: HashMap<String, Option<String>>,
    pub title_pending: bool,
    pub active_output: bool,
    pub queued: Vec<String>,
    /// Structured queue entries (desktop actions and previews).
    #[serde(default)]
    pub queue: Vec<QueuedPromptSnapshot>,
    #[serde(default)]
    pub queue_paused: bool,
    #[serde(default)]
    pub can_steer: bool,
    #[serde(default)]
    pub steering_id: Option<u64>,
    pub history_loading: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemSnapshot {
    pub key: u64,
    pub id: ItemId,
    pub data: TimelineItemData,
    pub started_ago_ms: Option<u64>,
    pub finished_ago_ms: Option<u64>,
    pub created_at_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum TimelineItemData {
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
        started_ago_ms: Option<u64>,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::events::{EffortState, PermissionMode};
    use crate::agent::provider::{LaunchConfig, ProviderKind};
    use crate::local::ServerMessage;
    use crate::state::types::{
        FollowUpBehavior, SessionMeta, SessionStats, SessionStatus, TitleSource, TitleStage,
    };

    fn empty_snapshot() -> StateSnapshot {
        StateSnapshot {
            workspaces: Vec::new(),
            active_workspace: None,
            sessions: Vec::new(),
            agents: Vec::new(),
            default_agent: None,
            default_models: Vec::new(),
            default_permission_modes: Vec::new(),
            remember_last_used: false,
            agent_launch: Vec::new(),
            agent_models: Vec::new(),
            automations: Vec::new(),
            automation_runs: Vec::new(),
            bots: Vec::new(),
            theme: "system".to_owned(),
            language: "auto".to_owned(),
            auto_title_summary: false,
            prevent_sleep: false,
            lan_access: false,
            http_proxy: String::new(),
            http_proxy_bypass: String::new(),
            quotas: Vec::new(),
            quota_refreshing: false,
            quota_enabled_providers: Vec::new(),
            persist_error: None,
            sidebar_width: 244.0,
            follow_up_behavior: FollowUpBehavior::Queue,
        }
    }

    #[test]
    fn typed_snapshot_matches_client_value_frame() {
        let mut snapshot = empty_snapshot();
        snapshot.sessions.push(SessionSnapshot {
            id: 7,
            meta: SessionMeta {
                model_log: crate::state::model_log::ModelLog::default(),
                title: "Hello".to_owned(),
                title_source: TitleSource::Default,
                title_stage: TitleStage::Seed,
                status: SessionStatus::Idle,
                provider: ProviderKind::Claude,
                session_id: None,
                started: false,
                draft: false,
                model: None,
                permission_mode: PermissionMode::Ask,
                cost_usd: None,
                context_tokens: None,
                context_window: None,
                context_ratio: None,
                updated_at: 1_700_000_000_000,
                pinned: false,
                archived: false,
                automation_id: None,
                bot_id: None,
                bot_home: false,
                last_message_preview: None,
            },
            items: Vec::new(),
            permission: None,
            attention: false,
            models: Vec::new(),
            models_loaded: false,
            permission_modes: Vec::new(),
            slash_commands: Vec::new(),
            stats: SessionStats::default(),
            effort: EffortState::default(),
            effort_by_model: HashMap::new(),
            title_pending: false,
            active_output: false,
            queued: Vec::new(),
            queue: Vec::new(),
            queue_paused: false,
            can_steer: false,
            steering_id: None,
            history_loading: false,
        });
        let typed = ServerMessage::State {
            snapshot: snapshot.clone(),
        };
        let line = serde_json::to_string(&typed).unwrap();
        let client: ServerMessage = serde_json::from_str(&line).unwrap();
        assert_eq!(
            client,
            ServerMessage::State {
                snapshot: serde_json::to_value(&snapshot).unwrap(),
            }
        );
        assert_eq!(
            serde_json::from_str::<ServerMessage<StateSnapshot>>(&line).unwrap(),
            typed
        );
        let _ = LaunchConfig::default();
    }
}
