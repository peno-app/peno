//! Phone session-list projection and session controls.

use std::path::Path;

use super::command::{access, eligible_agents, member, new_agent};
use super::conversation::conversation;
use super::{CAPABILITIES, MISSING, SharedWorkspace};

use crate::agent::events::ModelInfo;
use relay_probe::app::{
    AgentOption, EffortOption, MAX_FRAME_BYTES, ModelOption, Session, SessionControls, View,
    Workspace,
};

use crate::state::{SessionModel, Store, WorkspaceId, WorkspaceModel};

// Compact JSON, including a u64::MAX reply: reserve 1 KiB for the Update and
// workspace header. Allow 152 bytes per row including the timestamp and
// separator, and up to six bytes per escaped title scalar.
const MAX_LABEL_CHARS: usize = 80;
const MAX_SESSIONS: usize = 96;
const HEADER_BYTES: usize = 1024;
const MAX_ROW_BYTES: usize = 152;
const MAX_TITLE_CHARS: usize = ((MAX_FRAME_BYTES - HEADER_BYTES) / MAX_SESSIONS - MAX_ROW_BYTES) / 6;

pub(super) fn label(text: &str, truncated: &mut bool) -> String {
    limited_label(text, MAX_LABEL_CHARS, truncated)
}

fn limited_label(text: &str, limit: usize, truncated: &mut bool) -> String {
    let out: String = text.chars().take(limit).collect();
    *truncated |= out.len() < text.len();
    out
}

pub(super) fn summary(store: Store, model: SessionModel, truncated: &mut bool) -> Session {
    let (status, writable) = access(store, model);
    model.meta.with_untracked(|meta| Session {
        id: model.id,
        title: limited_label(&meta.title, MAX_TITLE_CHARS, truncated),
        agent: meta.provider.display_name().to_owned(),
        status,
        writable,
        pinned: meta.pinned,
        updated_at_ms: (meta.updated_at != 0).then_some(meta.updated_at),
    })
}

pub(super) fn workspace_list(store: Store, active: WorkspaceId) -> View {
    let workspaces = store.workspaces_signal().with_untracked(|entries| {
        entries
            .iter()
            .map(|workspace| {
                let name = workspace
                    .name
                    .get_untracked()
                    .filter(|name| !name.is_empty())
                    .map(|name| name.to_string())
                    .unwrap_or_else(|| {
                        Path::new(workspace.path.get_untracked().as_ref())
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or("/")
                            .to_owned()
                    });
                Workspace {
                    id: workspace.id,
                    name,
                }
            })
            .collect()
    });
    View::Workspaces { active, workspaces }
}

pub(super) fn sessions(store: Store, workspace: WorkspaceModel) -> View {
    let mut truncated = false;
    let name = workspace.name.get_untracked();
    let path = workspace.path.get_untracked();
    let name = name
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| Path::new(path.as_str()).file_name()?.to_str())
        .unwrap_or("/");
    let sessions = workspace.sessions.with_untracked(|entries| {
        let mut rows: Vec<(bool, u64, usize)> = entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                entry.model.meta.with_untracked(|meta| {
                    (!meta.archived).then_some((meta.pinned, meta.updated_at, index))
                })
            })
            .collect();
        rows.sort_by(|left, right| {
            right
                .0
                .cmp(&left.0)
                .then(right.1.cmp(&left.1))
                .then(left.2.cmp(&right.2))
        });
        if rows.len() > MAX_SESSIONS {
            rows.truncate(MAX_SESSIONS);
            truncated = true;
        }
        rows.into_iter()
            .map(|(_, _, index)| summary(store, entries[index].model, &mut truncated))
            .collect()
    });
    let agents = eligible_agents(store)
        .into_iter()
        .map(|kind| AgentOption {
            id: kind.as_str().to_owned(),
            name: kind.display_name().to_owned(),
        })
        .collect();
    View::Sessions {
        workspace: label(name, &mut truncated),
        workspace_count: store.workspaces_signal().with_untracked(Vec::len),
        agent: new_agent(store).map(|kind| kind.display_name().to_owned()),
        agents,
        sessions,
        truncated,
        capabilities: CAPABILITIES,
    }
}

impl SharedWorkspace {
    pub(crate) fn snapshot(&self, store: Store) -> View {
        let Some(workspace) = store.workspace_by_id(self.id) else {
            return MISSING;
        };
        match self.open {
            None => sessions(store, workspace),
            Some(id) => member(workspace, id).map_or(MISSING, |model| conversation(store, model)),
        }
    }
}

fn model_option(model: &ModelInfo) -> ModelOption {
    ModelOption {
        id: model.id.clone(),
        provider: model.provider.clone(),
        name: if model.name.is_empty() {
            model.id.clone()
        } else {
            model.name.clone()
        },
    }
}

pub(super) fn controls(model: SessionModel) -> SessionControls {
    let (current, permission_mode) = model
        .meta
        .with_untracked(|meta| (meta.model.clone(), meta.permission_mode));
    let mut models: Vec<ModelOption> = model
        .models
        .with_untracked(|catalog| catalog.iter().map(model_option).collect());
    if let Some(current) = current.as_ref()
        && !models
            .iter()
            .any(|option| option.id == current.id && option.provider == current.provider)
    {
        models.insert(0, model_option(current));
    }
    let (effort, effort_options, allow_default_effort) = model.effort.with_untracked(|state| {
        (
            state.selected.clone(),
            state
                .options
                .iter()
                .map(|option| EffortOption {
                    id: option.id.clone(),
                    name: if option.label.is_empty() {
                        option.id.clone()
                    } else {
                        option.label.clone()
                    },
                })
                .collect(),
            state.allow_default,
        )
    });
    SessionControls {
        model: current.as_ref().map(model_option),
        models,
        effort,
        effort_options,
        allow_default_effort,
        permission_mode: permission_mode.as_str().to_owned(),
        permission_modes: model
            .permission_modes
            .with_untracked(|modes| modes.iter().map(|mode| mode.as_str().to_owned()).collect()),
    }
}
