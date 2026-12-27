//! Phone session-list projection and session controls.

use std::collections::HashSet;
use std::path::Path;

use super::command::{access, member, new_agent};
use super::conversation::conversation;
use super::{CAPABILITIES, HistoryPreview, MISSING, SharedWorkspace};

use crate::agent::events::ModelInfo;
use crate::agent::icons::provider_icon;
use peno_link::app::{
    AgentOption, EffortOption, MAX_FRAME_BYTES, ModelOption, Session, SessionControls, SlashGroup,
    SlashOption, Update, View, Workspace,
};

use crate::compat::{blocking, spawn};
use crate::state::{ItemData, ProviderKind, SessionModel, Store, WorkspaceModel, skills};

/// Keep the catalog out of streaming snapshots. Charge escaped JSON bytes per
/// option, leaving room for the array, envelope and maximum-width numeric IDs.
pub(super) fn slash_page(
    session: u64,
    provider: ProviderKind,
    commands: Vec<crate::agent::events::SlashCommand>,
    skills: Vec<skills::AgentSkill>,
    offset: usize,
) -> View {
    let mut options = Vec::new();
    for command in commands {
        if crate::state::composer::LOCAL_COMMANDS
            .iter()
            .any(|local| local.name.eq_ignore_ascii_case(&command.name))
        {
            continue;
        }
        let description = if command.description.trim().is_empty() {
            crate::i18n::tr("Agent command", "智能体命令").to_owned()
        } else {
            command.description.trim().to_owned()
        };
        options.push(SlashOption {
            token: format!("/{}", command.name),
            description,
            group: SlashGroup::Agent,
            local: false,
        });
    }
    for skill in skills.into_iter().filter(|s| skills::token_safe(&s.name)) {
        options.push(SlashOption {
            token: skills::skill_token(provider, &skill.name),
            description: if skill.description.is_empty() {
                crate::i18n::tr("Skill", "技能").to_owned()
            } else {
                skill.description
            },
            group: SlashGroup::Skill,
            local: false,
        });
    }
    let local = crate::state::composer::LOCAL_COMMANDS
        .iter()
        .map(|command| SlashOption {
            token: format!("/{}", command.name),
            description: command.description(),
            group: SlashGroup::Local,
            local: true,
        });
    let mut all = local.chain(options).collect::<Vec<_>>();
    all.sort_by_key(|option| match option.group {
        SlashGroup::Local => 0,
        SlashGroup::Agent => 1,
        SlashGroup::Skill => 2,
    });

    let mut remaining = MAX_FRAME_BYTES - 256;
    let mut page = Vec::new();
    let mut has_more = false;
    for option in all.into_iter().skip(offset) {
        let cost = serde_json::to_vec(&option)
            .expect("serialize slash option")
            .len()
            + 1;
        if cost > remaining {
            has_more = true;
            break;
        }
        remaining -= cost;
        page.push(option);
    }
    View::Skills {
        session,
        options: page,
        has_more,
    }
}

const MAX_LABEL_CHARS: usize = 80;
const MAX_SESSIONS: usize = 96;

pub(super) fn label(text: &str, truncated: &mut bool) -> String {
    let out: String = text.chars().take(MAX_LABEL_CHARS).collect();
    *truncated |= out.len() < text.len();
    out
}

pub(super) fn summary(store: Store, model: SessionModel, truncated: &mut bool) -> Session {
    let (status, writable) = access(store, model);
    model.meta.with_untracked(|meta| Session {
        id: model.id,
        title: label(&meta.title, truncated),
        agent: meta.provider.display_name().to_owned(),
        agent_id: Some(meta.provider.as_str().to_owned()),
        status,
        writable,
        pinned: meta.pinned,
        updated_at_ms: (meta.updated_at != 0).then_some(meta.updated_at),
        last_message: None,
    })
}

fn message_preview(data: &ItemData) -> Option<String> {
    let text = match data {
        ItemData::User { text, attachments } if text.trim().is_empty() => {
            // Use only the display name, never the local preview path or image data.
            attachments.first()?.name.rsplit(['/', '\\']).next()?
        }
        ItemData::User { text, .. } | ItemData::Assistant { text, .. } => text,
        _ => return None,
    };
    peno_chat_presentation::message_preview(text)
}

fn last_message(store: Store, id: u64) -> Option<String> {
    let model = store.session_model(id)?;
    let live = model.items.with_untracked(|items| {
        items
            .iter()
            .rev()
            .find_map(|slot| slot.data.with_untracked(message_preview))
    });
    if live.is_some() {
        return live;
    }

    // Restored timelines are lazy. Read only a few at a time off the engine thread,
    // without opening sessions or retaining their history in desktop snapshots.
    static READS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    store.inner.with(|inner| {
        let rt = inner.runtime.get_mut(&id)?;
        if rt.history_loaded || rt.history_loading {
            return None;
        }
        match &rt.history_preview {
            HistoryPreview::Ready(preview) => return preview.clone(),
            HistoryPreview::Loading => return None,
            HistoryPreview::Unread => {}
        }
        // Later snapshots pick up remaining rows in list order.
        let permit = READS.try_acquire().ok()?;
        let stored_id = model.meta.with_untracked(|meta| meta.session_id.clone())?;
        let provider = rt.provider;
        let cwd = rt.cwd.clone();
        rt.history_preview = HistoryPreview::Loading;
        spawn(async move {
            let preview = blocking(move || {
                let _permit = permit;
                provider
                    .load_history(&cwd, &stored_id)?
                    .items
                    .into_iter()
                    .rev()
                    .find_map(|item| message_preview(&ItemData::from_item(item)))
            })
            .await
            .ok()
            .flatten();
            store.inner.with(|inner| {
                if let Some(rt) = inner.runtime.get_mut(&id) {
                    rt.history_preview = HistoryPreview::Ready(preview);
                }
            });
        });
        None
    })
}

fn workspace_name(workspace: WorkspaceModel) -> String {
    workspace
        .name
        .get_untracked()
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            Path::new(workspace.path.get_untracked().as_str())
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("/")
                .to_owned()
        })
}

fn agent_options(store: Store) -> Vec<AgentOption> {
    store
        .selectable_agents()
        .into_iter()
        .map(|kind| AgentOption {
            id: kind.as_str().to_owned(),
            name: kind.display_name().to_owned(),
        })
        .collect()
}

/// Both the session list and the new-session picker use the same SVG map.
/// Prioritize visible rows (including read-only agents) in bounded replies.
fn agent_marks<'a>(
    agents: &'a [AgentOption],
    sessions: impl Iterator<Item = &'a Session>,
) -> impl Iterator<Item = (&'static str, &'static str)> {
    let mut seen = HashSet::new();
    sessions
        .filter_map(|row| row.agent_id.as_deref())
        .chain(agents.iter().map(|agent| agent.id.as_str()))
        .filter(move |id| seen.insert(*id))
        .filter_map(ProviderKind::from_name)
        .map(|kind| (kind.as_str(), provider_icon(kind)))
}

fn session_rows(store: Store, workspace: WorkspaceModel, limit: usize) -> (Vec<Session>, bool) {
    workspace.sessions.with_untracked(|entries| {
        let mut rows: Vec<(bool, u64, usize)> = entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                entry.model.meta.with_untracked(|meta| {
                    (!meta.archived && meta.bot_id.is_none()).then_some((
                        meta.pinned,
                        meta.updated_at,
                        index,
                    ))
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
        let mut truncated = rows.len() > limit;
        let sessions = rows
            .into_iter()
            .take(limit)
            .map(|(_, _, index)| summary(store, entries[index].model, &mut truncated))
            .collect();
        (sessions, truncated)
    })
}

pub(super) fn sessions(store: Store, workspace: WorkspaceModel) -> View {
    let (sessions, mut truncated) = session_rows(store, workspace, MAX_SESSIONS);
    let list = View::Sessions {
        workspace: label(&workspace_name(workspace), &mut truncated),
        workspace_count: store.workspaces_signal().with_untracked(|list| {
            list.iter()
                .filter(|workspace| workspace.bot_owner.is_none())
                .count()
        }),
        agent: new_agent(store).map(|kind| kind.display_name().to_owned()),
        agents: agent_options(store),
        agent_icons: Default::default(),
        sessions,
        truncated,
        capabilities: CAPABILITIES,
    };
    with_list_details(list, |id| last_message(store, id))
}

fn with_list_details(view: View, preview: impl Fn(u64) -> Option<String>) -> View {
    // Charge escaped JSON and the widest reply ID. Reserve rows first, then
    // icons, so a long reply never displaces a session or its agent mark.
    let mut update = Update {
        reply: u64::MAX,
        view,
    };
    let mut used = serde_json::to_vec(&update)
        .expect("serialize session list")
        .len();
    let View::Sessions {
        agents,
        agent_icons,
        sessions,
        truncated,
        ..
    } = &mut update.view
    else {
        return update.view;
    };
    while used > MAX_FRAME_BYTES {
        let Some(row) = sessions.pop() else {
            return View::Error {
                reason: peno_link::app::Problem::Unavailable,
            };
        };
        used -= serde_json::to_vec(&row).expect("serialize session").len();
        *truncated = true;
    }

    // A serialized tuple conservatively covers an escaped map entry and its comma.
    let mut remaining = MAX_FRAME_BYTES.saturating_sub(used + r#","agent_icons":{}"#.len());
    for (id, svg) in agent_marks(agents, sessions.iter()) {
        let cost = serde_json::to_vec(&(id, svg))
            .expect("serialize agent icon")
            .len();
        if cost <= remaining {
            remaining -= cost;
            agent_icons.insert(id.to_owned(), svg.to_owned());
        }
    }
    for row in sessions {
        const FIELD: usize = r#","last_message":"#.len();
        if remaining <= FIELD + 2 {
            break;
        }
        if let Some(message) = preview(row.id) {
            let cost = FIELD
                + serde_json::to_vec(&message)
                    .expect("serialize preview")
                    .len();
            if cost <= remaining {
                remaining -= cost;
                row.last_message = Some(message);
            }
        }
    }
    update.view
}

impl SharedWorkspace {
    pub(super) fn directory(&mut self, store: Store) -> View {
        let workspaces = store.workspaces_signal().with_untracked(|entries| {
            entries
                .iter()
                .filter(|w| w.bot_owner.is_none())
                .map(|&workspace| {
                    // The directory is a logical snapshot, not a single bounded list frame.
                    let (mut sessions, _) = session_rows(store, workspace, usize::MAX);
                    for row in &mut sessions {
                        row.last_message = last_message(store, row.id);
                    }
                    Workspace {
                        id: workspace.id,
                        name: workspace_name(workspace)
                            .chars()
                            .take(MAX_LABEL_CHARS)
                            .collect(),
                        collapsed: workspace.collapsed.get_untracked(),
                        sessions,
                        truncated: false,
                    }
                })
                .collect::<Vec<_>>()
        });
        self.listed_workspaces = Some(workspaces.iter().map(|w| w.id).collect());
        if !workspaces.is_empty() && !workspaces.iter().any(|w| w.id == self.id) {
            self.id = workspaces[0].id;
        }
        let agents = agent_options(store);
        let agent_icons = agent_marks(&agents, workspaces.iter().flat_map(|w| &w.sessions))
            .map(|(id, svg)| (id.to_owned(), svg.to_owned()))
            .collect();
        View::Workspaces {
            active: self.id,
            workspaces,
            agent: new_agent(store).map(|kind| kind.display_name().to_owned()),
            agents,
            agent_icons,
            capabilities: CAPABILITIES,
            more: false,
        }
    }

    pub(crate) fn snapshot(&mut self, store: Store) -> View {
        if self.open.is_none() && self.listed_workspaces.is_some() {
            return self.directory(store);
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::provider::ALL_PROVIDERS;
    use peno_link::app::Status;

    #[test]
    fn empty_session_list_includes_the_entire_new_session_icon_catalog() {
        let list = View::Sessions {
            workspace: "Empty".into(),
            workspace_count: 1,
            agent: None,
            agents: ALL_PROVIDERS
                .iter()
                .map(|kind| AgentOption {
                    id: kind.as_str().into(),
                    name: kind.display_name().into(),
                })
                .collect(),
            agent_icons: Default::default(),
            sessions: vec![],
            truncated: false,
            capabilities: CAPABILITIES,
        };
        let View::Sessions { agent_icons, .. } = with_list_details(list, |_| None) else {
            panic!("expected sessions");
        };
        assert_eq!(agent_icons.len(), ALL_PROVIDERS.len());
        for &kind in ALL_PROVIDERS {
            assert_eq!(agent_icons[kind.as_str()], provider_icon(kind));
        }
    }

    fn snapshot(providers: &[ProviderKind], title: &str) -> View {
        let sessions = providers
            .iter()
            .cycle()
            .take(MAX_SESSIONS)
            .enumerate()
            .map(|(index, kind)| Session {
                id: u64::MAX - index as u64,
                title: title.to_owned(),
                agent: kind.display_name().to_owned(),
                agent_id: Some(kind.as_str().to_owned()),
                status: Status::Approval,
                writable: false,
                pinned: false,
                updated_at_ms: Some(u64::MAX),
                last_message: None,
            })
            .collect();
        let list = View::Sessions {
            workspace: "Demo".into(),
            workspace_count: 1,
            agent: None,
            agents: vec![],
            agent_icons: Default::default(),
            sessions,
            truncated: false,
            capabilities: CAPABILITIES,
        };
        let view = with_list_details(list, |_| Some("\0".repeat(MAX_LABEL_CHARS)));
        let update = Update {
            reply: u64::MAX,
            view,
        };
        assert!(serde_json::to_vec(&update).unwrap().len() <= MAX_FRAME_BYTES);
        update.view
    }

    #[test]
    fn previews_skip_non_messages_and_bound_multiline_text() {
        let history = [
            ItemData::User {
                text: " Earlier question ".into(),
                attachments: vec![],
            },
            ItemData::Assistant {
                text: format!("  First\n\t line  {}", "界".repeat(100)),
                streaming: true,
            },
            ItemData::Thinking {
                text: "private reasoning".into(),
                streaming: true,
                started_at: None,
                duration_ms: None,
            },
            ItemData::Notice {
                text: "Disconnected".into(),
                tone: crate::agent::reducer::NoticeTone::Warning,
            },
            ItemData::Assistant {
                text: "\n".into(),
                streaming: true,
            },
        ];
        assert_eq!(
            message_preview(&history[0]).as_deref(),
            Some("Earlier question")
        );
        let preview = history.iter().rev().find_map(message_preview).unwrap();
        assert_eq!(
            preview,
            format!("First line {}…", "界".repeat(MAX_LABEL_CHARS - 11))
        );
        let mut file = crate::agent::events::image_attachment(
            0,
            &crate::agent::events::ToolImage::new("image/png", "AAAA"),
        );
        file.name = "/tmp/photo.png".into();
        let image = ItemData::User {
            text: String::new(),
            attachments: vec![file],
        };
        assert_eq!(message_preview(&image).as_deref(), Some("photo.png"));
    }

    #[test]
    fn list_shares_desktop_icons_even_for_read_only_agents() {
        let View::Sessions {
            sessions,
            agent_icons,
            ..
        } = snapshot(ALL_PROVIDERS, "Review")
        else {
            panic!()
        };
        assert_eq!(sessions.len(), MAX_SESSIONS);
        assert_eq!(agent_icons.len(), ALL_PROVIDERS.len());
        assert!(sessions.first().unwrap().last_message.is_some());
        assert!(sessions.last().unwrap().last_message.is_none());
        for &kind in ALL_PROVIDERS {
            assert_eq!(agent_icons[kind.as_str()], provider_icon(kind));
        }
    }

    #[test]
    fn crowded_lists_prioritize_rows_over_icons_and_respect_json_escaping() {
        let providers = &[ProviderKind::Qoder];
        let View::Sessions {
            sessions,
            agent_icons,
            truncated,
            ..
        } = snapshot(providers, &"\0".repeat(72))
        else {
            panic!()
        };
        assert_eq!(sessions.len(), MAX_SESSIONS);
        assert!(agent_icons.is_empty());
        assert!(!truncated);
        let view = snapshot(providers, &"\0".repeat(MAX_LABEL_CHARS));
        assert!(matches!(
            view,
            View::Sessions {
                truncated: true,
                ..
            }
        ));
    }
}
