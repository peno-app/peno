//! Serializable snapshots of authoritative daemon state for local clients.

use std::time::Instant;

use super::{SessionId, SessionModel, Store};
use crate::state::types::{ItemData, QueuedPromptSnapshot};

pub use peno_daemon_api::state::snapshot::*;

fn ago_ms(instant: Instant) -> u64 {
    Instant::now()
        .saturating_duration_since(instant)
        .as_millis() as u64
}

fn timeline_data(data: &ItemData) -> TimelineItemData {
    match data {
        ItemData::User { text, attachments } => TimelineItemData::User {
            text: text.clone(),
            attachments: attachments.clone(),
        },
        ItemData::Assistant { text, streaming } => TimelineItemData::Assistant {
            text: text.clone(),
            streaming: *streaming,
        },
        ItemData::Thinking {
            text,
            streaming,
            started_at,
            duration_ms,
        } => TimelineItemData::Thinking {
            text: text.clone(),
            streaming: *streaming,
            started_ago_ms: started_at.map(ago_ms),
            duration_ms: *duration_ms,
        },
        ItemData::Tool(tool) => TimelineItemData::Tool(tool.clone()),
        ItemData::Notice { text, tone } => TimelineItemData::Notice {
            text: text.clone(),
            tone: *tone,
        },
        ItemData::TurnResult(summary) => TimelineItemData::TurnResult(summary.clone()),
        ItemData::ModelSwitch { from, to } => TimelineItemData::ModelSwitch {
            from: from.clone(),
            to: to.clone(),
        },
    }
}

fn session_snapshot(store: &Store, model: SessionModel) -> SessionSnapshot {
    let meta = model.meta.get_untracked();
    let items = model.items.with_untracked(|slots| {
        slots
            .iter()
            .map(|slot| ItemSnapshot {
                key: slot.key,
                id: slot.id,
                data: slot.data.with_untracked(timeline_data),
                started_ago_ms: slot.started_at.map(ago_ms),
                finished_ago_ms: slot
                    .finished_at
                    .with_untracked(|finished| finished.map(ago_ms)),
                created_at_ms: slot.created_at_ms,
            })
            .collect()
    });
    let history_loading = store.history_loading(model.id);
    let queue_entries = model.queue.get_untracked();
    let queue = queue_entries
        .iter()
        .map(|item| QueuedPromptSnapshot {
            id: item.id,
            text: item.text.clone(),
            attachments: item.attachments.iter().map(|a| a.metadata()).collect(),
        })
        .collect();
    let queued = queue_entries
        .iter()
        .map(|item| item.display_text())
        .collect();
    SessionSnapshot {
        id: model.id,
        meta,
        items,
        permission: model.permission.get_untracked(),
        attention: model.attention.get_untracked(),
        models: model.models.get_untracked(),
        models_loaded: model.models_loaded.get_untracked(),
        permission_modes: model.permission_modes.get_untracked(),
        slash_commands: model.slash_commands.get_untracked(),
        stats: model.stats.get_untracked(),
        effort: model.effort.get_untracked(),
        effort_by_model: model.effort_by_model.get_untracked(),
        title_pending: model.title_pending.get_untracked(),
        active_output: model.active_output.get_untracked(),
        queued,
        queue,
        queue_paused: model.queue_paused.get_untracked(),
        can_steer: store.can_steer_session(&model),
        steering_id: store.steering_id(model.id),
        history_loading,
    }
}

impl Store {
    pub fn history_loading(&self, id: SessionId) -> bool {
        self.inner
            .with(|inner| inner.runtime.get(&id).is_some_and(|rt| rt.history_loading))
    }

    pub fn snapshot(&self) -> StateSnapshot {
        let mut sessions = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let workspaces = self.workspaces_signal().with_untracked(|list| {
            list.iter()
                .map(|workspace| {
                    let session_ids = workspace.sessions.with_untracked(|entries| {
                        entries
                            .iter()
                            .map(|entry| {
                                if seen.insert(entry.id) {
                                    sessions.push(session_snapshot(self, entry.model));
                                }
                                entry.id
                            })
                            .collect::<Vec<_>>()
                    });
                    WorkspaceSnapshot {
                        id: workspace.id,
                        path: workspace.path.get_untracked().to_string(),
                        bot_owner: workspace.bot_owner,
                        sessions: session_ids,
                        active: workspace.active.get_untracked(),
                        git: workspace.git.get_untracked(),
                        icon: workspace.icon.get_untracked().to_persisted(),
                        name: workspace.name.get_untracked().map(|name| name.to_string()),
                        collapsed: workspace.collapsed.get_untracked(),
                        last_selection: workspace.last_selection.get_untracked(),
                    }
                })
                .collect::<Vec<_>>()
        });
        let agents = self.agents_signal().get_untracked();
        let default_agent = self.default_agent_signal().get_untracked();
        let default_models = self
            .default_models_signal()
            .get_untracked()
            .into_iter()
            .collect();
        let default_permission_modes = self
            .default_permission_modes_signal()
            .get_untracked()
            .into_iter()
            .collect();
        let remember_last_used = self.remember_last_used_signal().get_untracked();
        let agent_launch = self
            .agent_launch_signal()
            .get_untracked()
            .into_iter()
            .collect();
        let agent_models = self
            .agent_models_signal()
            .get_untracked()
            .into_iter()
            .collect();
        let automations = self.automations_signal().get_untracked();
        let automation_runs = self.automation_runs_signal().get_untracked();
        let bots = self.bots_signal().get_untracked();
        let theme = self.theme_signal().get_untracked();
        let language = self.language_signal().get_untracked();
        let auto_title_summary = self.auto_title_summary_signal().get_untracked();
        let prevent_sleep = self.prevent_sleep_signal().get_untracked();
        let lan_access = self.lan_access_signal().get_untracked();
        let http_proxy = self.http_proxy_signal().get_untracked();
        let http_proxy_bypass = self.http_proxy_bypass_signal().get_untracked();
        let quotas = self.quotas_signal().get_untracked();
        let quota_enabled_providers = self
            .quota_enabled_providers()
            .into_iter()
            .map(|provider| provider.as_str().to_owned())
            .collect();
        let sidebar_width = self.sidebar_width_signal().get_untracked();
        let follow_up_behavior = self.follow_up_behavior_signal().get_untracked();
        let persist_error = self
            .inner
            .with(|i| i.persist.as_ref().and_then(|writer| writer.last_error()));
        let active_workspace = self.active_workspace_index();
        StateSnapshot {
            workspaces,
            active_workspace,
            sessions,
            agents,
            default_agent,
            default_models,
            default_permission_modes,
            remember_last_used,
            agent_launch,
            agent_models,
            automations,
            automation_runs,
            bots,
            theme: theme.as_str().to_owned(),
            language: language.as_str().to_owned(),
            auto_title_summary,
            prevent_sleep,
            lan_access,
            http_proxy,
            http_proxy_bypass,
            quotas,
            quota_refreshing: !self
                .quota_refresh_in_flight_signal()
                .with_untracked(Vec::is_empty)
                || !self
                    .quota_refresh_pending_signal()
                    .with_untracked(Vec::is_empty),
            quota_enabled_providers,
            persist_error,
            sidebar_width,
            follow_up_behavior,
        }
    }
}
