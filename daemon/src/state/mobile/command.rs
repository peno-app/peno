//! Phone command dispatch onto desktop store actions.

use super::attachments::stage_files;
use super::conversation::history;
use super::view::sessions;
use super::{MISSING, SharedWorkspace};

use peno_link::app::{Command, Decision, MAX_PROMPT_BYTES, Problem, Status, View};

use crate::state::{
    PermissionDecision, PermissionMode, ProviderKind, SessionId, SessionModel, SessionStatus,
    Store, WorkspaceModel, composer,
};

impl SharedWorkspace {
    pub(crate) fn dispatch(&mut self, store: Store, command: Command) -> View {
        if matches!(&command, Command::Quotas {} | Command::RefreshQuotas { .. }) {
            return match &command {
                Command::Quotas {} => super::usage::view(store),
                Command::RefreshQuotas { provider } => {
                    let Ok(provider) = super::usage::provider_kind(provider.as_deref()) else {
                        return View::Error {
                            reason: Problem::Unavailable,
                        };
                    };
                    store.request_quota_refresh(provider);
                    super::usage::view(store)
                }
                _ => unreachable!(),
            };
        }
        if matches!(&command, Command::Workspaces {}) {
            self.open = None;
            self.incoming.borrow_mut().clear();
            return self.directory(store);
        }
        match &command {
            Command::RenameWorkspace {
                workspace: id,
                name,
            } => {
                let Some(target) = store
                    .workspace_by_id(*id)
                    .filter(|workspace| workspace.bot_owner.is_none())
                else {
                    return MISSING;
                };
                store.rename_workspace(target.id, name.clone());
                return self.directory(store);
            }
            Command::SetWorkspaceIcon {
                workspace: id,
                icon,
            } => {
                let Some(target) = store
                    .workspace_by_id(*id)
                    .filter(|workspace| workspace.bot_owner.is_none())
                else {
                    return MISSING;
                };
                match icon.as_deref() {
                    Some(icon) if crate::state::BUILTIN_WORKSPACE_ICONS.contains(&icon) => {
                        store.set_workspace_icon_builtin(target.id, icon);
                    }
                    Some(_) => {
                        return View::Error {
                            reason: Problem::Unavailable,
                        };
                    }
                    None => store.clear_workspace_icon(target.id),
                }
                return self.directory(store);
            }
            Command::SetWorkspaceIconImage {
                workspace: id,
                attachment,
            } => {
                let Some(target) = store
                    .workspace_by_id(*id)
                    .filter(|workspace| workspace.bot_owner.is_none())
                else {
                    self.clear_incoming_attachments();
                    return MISSING;
                };
                let mut attached = match self.take_attachments(std::slice::from_ref(attachment)) {
                    Ok(items)
                        if items.len() == 1
                            && items[0].kind == crate::agent::events::AttachmentKind::Image =>
                    {
                        items
                    }
                    _ => {
                        return View::Error {
                            reason: Problem::InvalidPrompt,
                        };
                    }
                };
                let file = attached.remove(0);
                let ext = match file.mime.as_str() {
                    "image/png" => "png",
                    "image/jpeg" => "jpg",
                    "image/webp" => "webp",
                    "image/gif" => "gif",
                    _ => {
                        return View::Error {
                            reason: Problem::InvalidPrompt,
                        };
                    }
                };
                let Some(bytes) = file.data else {
                    return View::Error {
                        reason: Problem::InvalidPrompt,
                    };
                };
                if store
                    .set_workspace_icon_from_bytes(target.id, &bytes, ext)
                    .is_err()
                {
                    return View::Error {
                        reason: Problem::Unavailable,
                    };
                }
                return self.directory(store);
            }
            Command::RefreshWorkspaceIcon { workspace: id } => {
                let Some(target) = store
                    .workspace_by_id(*id)
                    .filter(|workspace| workspace.bot_owner.is_none())
                else {
                    return MISSING;
                };
                if store.workspace_github_owner(target.id).is_none() {
                    return View::Error {
                        reason: Problem::Unavailable,
                    };
                }
                crate::compat::spawn(async move {
                    let _ = store.refresh_workspace_icon_from_github(target.id).await;
                });
                return self.directory(store);
            }
            Command::LoadWorkspaceIcon {
                workspace: id,
                hash,
            } => {
                let Some(target) = store
                    .workspace_by_id(*id)
                    .filter(|workspace| workspace.bot_owner.is_none())
                else {
                    return MISSING;
                };
                let Some(bytes) = store.workspace_icon_thumbnail(target.id, hash) else {
                    return View::Error {
                        reason: Problem::Unavailable,
                    };
                };
                use base64::Engine;
                let data = base64::engine::general_purpose::STANDARD.encode(bytes);
                return View::WorkspaceIcon {
                    workspace: target.id,
                    hash: hash.clone(),
                    mime: "image/png".into(),
                    data,
                };
            }
            Command::RemoveWorkspace { workspace: id } => {
                let Some(target) = store
                    .workspace_by_id(*id)
                    .filter(|workspace| workspace.bot_owner.is_none())
                else {
                    return MISSING;
                };
                if self.id == target.id {
                    self.open = None;
                }
                store.remove_workspace(target.id);
                return self.directory(store);
            }
            _ => {}
        }
        if let Command::SelectWorkspace { workspace: id } = &command {
            if self.open.is_some()
                || !self
                    .listed_workspaces
                    .as_ref()
                    .is_some_and(|ids| ids.contains(id))
            {
                return View::Error {
                    reason: Problem::Unavailable,
                };
            }
            let Some(target) = store
                .workspace_by_id(*id)
                .filter(|workspace| workspace.bot_owner.is_none())
            else {
                return View::Error {
                    reason: Problem::Missing,
                };
            };
            self.id = target.id;
            self.open = None;
            self.incoming.borrow_mut().clear();
            return sessions(store, target);
        }
        if let Command::New {
            agent,
            workspace: target_id,
        } = &command
        {
            self.incoming.borrow_mut().clear();
            let target = match target_id {
                Some(id) => store.workspace_by_id(*id),
                None => store.workspace_by_id(self.id),
            }
            .filter(|workspace| workspace.bot_owner.is_none());
            let Some(workspace) = target else {
                // Do not move the link's selection when the requested target is gone.
                return MISSING;
            };
            let selection = match agent.as_deref() {
                None => {
                    let selection = store.new_session_selection(Some(workspace));
                    if !store.is_agent_available(selection.kind) {
                        return View::Error {
                            reason: Problem::NoAgent,
                        };
                    }
                    selection
                }
                Some(id) => {
                    let Some(kind) =
                        ProviderKind::from_name(id).filter(|&kind| store.is_agent_available(kind))
                    else {
                        return View::Error {
                            reason: Problem::NoAgent,
                        };
                    };
                    store.new_session_selection_for_agent(Some(workspace), kind)
                }
            };
            if workspace.id != self.id
                && let Some(previous) = store.workspace_by_id(self.id)
            {
                // Leaving a workspace for a new-session target drops its untouched empty drafts;
                // a draft with desktop composer content is kept.
                store.discard_empty_drafts_except(previous, None);
            }
            let entry = store.new_session_in(workspace, selection);
            let session = entry.id;
            self.id = workspace.id;
            self.open = Some(session);
            store.ensure_models_loaded(session);
            return self.snapshot(store);
        }
        let Some(workspace) = store.workspace_by_id(self.id) else {
            return MISSING;
        };
        match command {
            Command::Workspaces {}
            | Command::SelectWorkspace { .. }
            | Command::RenameWorkspace { .. }
            | Command::SetWorkspaceIcon { .. }
            | Command::SetWorkspaceIconImage { .. }
            | Command::RefreshWorkspaceIcon { .. }
            | Command::LoadWorkspaceIcon { .. }
            | Command::RemoveWorkspace { .. }
            | Command::Quotas {}
            | Command::RefreshQuotas { .. } => {
                unreachable!("workspace commands are handled before session commands")
            }
            Command::List {} => {
                self.listed_workspaces = None;
                self.open = None;
                self.incoming.borrow_mut().clear();
            }
            Command::New { .. } => {
                unreachable!("new session is handled before session commands")
            }
            Command::Open { session } => {
                self.incoming.borrow_mut().clear();
                let Some(model) = member(workspace, session) else {
                    return MISSING;
                };
                store.ensure_history_loaded(session);
                store.ensure_models_loaded(model.id);
                self.open = Some(session);
            }
            Command::SendAttachments {
                session,
                text,
                attachments,
            } => {
                let Some(model) = member(workspace, session).filter(|_| self.open == Some(session))
                else {
                    self.incoming.borrow_mut().clear();
                    return MISSING;
                };
                if text.len() > MAX_PROMPT_BYTES
                    || (text.trim().is_empty() && attachments.is_empty())
                {
                    self.incoming.borrow_mut().clear();
                    return View::Error {
                        reason: Problem::InvalidPrompt,
                    };
                }
                let (status, writable) = access(store, model);
                if !writable {
                    self.incoming.borrow_mut().clear();
                    return View::Error {
                        reason: Problem::ReadOnly,
                    };
                }
                let attached = match self.take_attachments(&attachments) {
                    Ok(attached) => attached,
                    Err(reason) => return View::Error { reason },
                };
                let Ok((dir, files)) = stage_files(attached) else {
                    return View::Error {
                        reason: Problem::Unavailable,
                    };
                };
                if status == Status::Idle {
                    if !store.send_message_with_attachments(session, &text, files) {
                        return View::Error {
                            reason: Problem::Busy,
                        };
                    }
                } else if store.enqueue_prompt(session, &text, files).is_err() {
                    return View::Error {
                        reason: Problem::Busy,
                    };
                }
                store.inner.with(|inner| {
                    if let Some(runtime) = inner.runtime.get_mut(&session) {
                        runtime.mobile_uploads.push(dir);
                    }
                });
            }
            Command::Send {
                session,
                text,
                picked_skill,
            } => {
                self.incoming.borrow_mut().clear();
                let Some(model) = member(workspace, session).filter(|_| self.open == Some(session))
                else {
                    return MISSING;
                };
                if text.len() > MAX_PROMPT_BYTES || text.trim().is_empty() {
                    return View::Error {
                        reason: Problem::InvalidPrompt,
                    };
                }
                let (status, writable) = access(store, model);
                if !writable {
                    return View::Error {
                        reason: Problem::ReadOnly,
                    };
                }
                let picked_skill_is_valid = picked_skill.as_deref().is_some_and(|token| {
                    let provider = model.meta.with_untracked(|meta| meta.provider);
                    let scanned = store.agent_skills(workspace, provider);
                    let catalog = model.slash_commands.with_untracked(|reported| {
                        crate::state::skills::build_catalog(provider, reported, &scanned)
                    });
                    catalog.skills.iter().any(|skill| {
                        crate::state::skills::skill_token(provider, &skill.name) == token
                    })
                });
                if !picked_skill_is_valid
                    && let Some((name, _)) = composer::parse_leading_slash(text.trim())
                    && store.handle_local_command(workspace, model, name)
                {
                    self.open = workspace.active.get_untracked();
                    return self.snapshot(store);
                }
                if status == Status::Idle {
                    if !store.send_message(session, &text) {
                        return View::Error {
                            reason: Problem::Busy,
                        };
                    }
                } else if !store.queue_message(session, &text) {
                    return View::Error {
                        reason: Problem::Busy,
                    };
                }
            }
            Command::Stop { session } => {
                let Some(model) = member(workspace, session).filter(|_| self.open == Some(session))
                else {
                    return MISSING;
                };
                store.stop_session(model.id);
            }
            Command::WithdrawQueued { session, id } => {
                let Some(model) = member(workspace, session).filter(|_| self.open == Some(session))
                else {
                    return MISSING;
                };
                let editable = model.queue.with_untracked(|queue| {
                    queue
                        .iter()
                        .find(|item| item.id == id)
                        .map(|item| item.attachments.is_empty())
                });
                match editable {
                    None => {
                        return View::Error {
                            reason: Problem::Stale,
                        };
                    }
                    Some(false) => {
                        return View::Error {
                            reason: Problem::Unavailable,
                        };
                    }
                    Some(true) => {}
                }
                let Some(draft) = store.withdraw_queued(model.id, id) else {
                    return View::Error {
                        reason: Problem::Stale,
                    };
                };
                return View::QueuedDraft {
                    session: model.id,
                    id,
                    text: draft.text,
                };
            }
            Command::RemoveQueued { session, id } => {
                let Some(model) = member(workspace, session).filter(|_| self.open == Some(session))
                else {
                    return MISSING;
                };
                if !store.remove_queued(model.id, id) {
                    return View::Error {
                        reason: Problem::Stale,
                    };
                }
            }
            Command::PromoteQueued { session, id } => {
                let Some(model) = member(workspace, session).filter(|_| self.open == Some(session))
                else {
                    return MISSING;
                };
                if store.promote_queued(model.id, id).is_none() {
                    return View::Error {
                        reason: Problem::Stale,
                    };
                }
            }
            Command::ResumeQueue { session } => {
                let Some(model) = member(workspace, session).filter(|_| self.open == Some(session))
                else {
                    return MISSING;
                };
                if !store.resume_queue(model.id) {
                    return View::Error {
                        reason: Problem::Stale,
                    };
                }
            }
            Command::Respond {
                session,
                request_id,
                decision,
            } => {
                let Some(model) = member(workspace, session).filter(|_| self.open == Some(session))
                else {
                    return MISSING;
                };
                let pending = model
                    .permission
                    .with_untracked(|pending| pending.as_ref().map(|p| p.request_id.clone()));
                if pending.as_deref() != Some(request_id.as_str()) {
                    return View::Error {
                        reason: Problem::Stale,
                    };
                }
                let decision = match decision {
                    Decision::AllowOnce => PermissionDecision::AllowOnce,
                    Decision::AllowAlways => PermissionDecision::AllowAlways,
                    Decision::Deny => PermissionDecision::Deny,
                };
                store.respond_permission(model.id, decision);
            }
            Command::Skills { session, offset } => {
                let Some(model) = member(workspace, session).filter(|_| self.open == Some(session))
                else {
                    return MISSING;
                };
                if !access(store, model).1 {
                    return View::Error {
                        reason: Problem::ReadOnly,
                    };
                }
                let provider = model.meta.with_untracked(|meta| meta.provider);
                let scanned = store.agent_skills(workspace, provider);
                let catalog = model.slash_commands.with_untracked(|reported| {
                    crate::state::skills::build_catalog(provider, reported, &scanned)
                });
                return super::view::slash_page(
                    session,
                    provider,
                    catalog.commands,
                    catalog.skills,
                    offset,
                );
            }
            Command::History { session, before } => {
                let Some(model) = member(workspace, session).filter(|_| self.open == Some(session))
                else {
                    return MISSING;
                };
                return history(model, before);
            }
            Command::Rename { session, title } => {
                let Some(model) = member(workspace, session) else {
                    return MISSING;
                };
                let title = title.trim();
                if title.is_empty() {
                    return View::Error {
                        reason: Problem::Unavailable,
                    };
                }
                store.rename_session(workspace, model.id, title.to_owned());
            }
            Command::Delete { session } => {
                if member(workspace, session).is_none() {
                    return MISSING;
                }
                store.delete_session_in(workspace, session);
                if self.open == Some(session) {
                    self.open = None;
                }
            }
            Command::Pin { session, pinned } => {
                let Some(model) = member(workspace, session) else {
                    return MISSING;
                };
                store.set_session_pinned(workspace, model.id, pinned);
            }
            Command::Archive { session, archived } => {
                let Some(model) = member(workspace, session) else {
                    return MISSING;
                };
                store.set_session_archived(workspace, model.id, archived);
                if archived && self.open == Some(session) {
                    self.open = None;
                }
            }
            Command::SetModel {
                session,
                id,
                provider,
            } => {
                let Some(model) = member(workspace, session).filter(|_| self.open == Some(session))
                else {
                    return MISSING;
                };
                let chosen = model
                    .models
                    .with_untracked(|models| {
                        models
                            .iter()
                            .find(|option| {
                                option.id == id && option.provider.as_deref() == provider.as_deref()
                            })
                            .cloned()
                    })
                    .or_else(|| {
                        model.meta.with_untracked(|meta| {
                            meta.model.clone().filter(|option| {
                                option.id == id && option.provider.as_deref() == provider.as_deref()
                            })
                        })
                    });
                let Some(chosen) = chosen else {
                    return View::Error {
                        reason: Problem::Unavailable,
                    };
                };
                store.set_session_model(model.id, chosen);
            }
            Command::RefreshModels { session, force } => {
                let Some(model) = member(workspace, session).filter(|_| self.open == Some(session))
                else {
                    return MISSING;
                };
                let kind = model.meta.get_untracked().provider;
                store.refresh_agent_models(kind, force);
            }
            Command::SetEffort { session, effort } => {
                let Some(model) = member(workspace, session).filter(|_| self.open == Some(session))
                else {
                    return MISSING;
                };
                let valid = model.effort.with_untracked(|state| match &effort {
                    Some(id) => state.supports(id),
                    None => state.allow_default,
                });
                if !valid {
                    return View::Error {
                        reason: Problem::Unavailable,
                    };
                }
                store.set_session_effort(model.id, effort);
            }
            Command::SetPermissionMode { session, mode } => {
                let Some(model) = member(workspace, session).filter(|_| self.open == Some(session))
                else {
                    return MISSING;
                };
                if !access(store, model).1 {
                    return View::Error {
                        reason: Problem::ReadOnly,
                    };
                }
                let Some(mode) = PermissionMode::from_name(&mode) else {
                    return View::Error {
                        reason: Problem::Unavailable,
                    };
                };
                let supported = model
                    .permission_modes
                    .with_untracked(|modes| modes.contains(&mode));
                if !supported {
                    return View::Error {
                        reason: Problem::Unavailable,
                    };
                }
                store.set_session_permission_mode(model.id, mode);
            }
        }
        self.snapshot(store)
    }
}

pub(super) fn member(workspace: WorkspaceModel, id: SessionId) -> Option<SessionModel> {
    workspace.sessions.with_untracked(|entries| {
        entries
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| entry.model)
    })
}

pub(super) fn new_agent(store: Store) -> Option<ProviderKind> {
    let kind = store.new_session_selection(None).kind;
    store.is_agent_available(kind).then_some(kind)
}

// Tool approvals follow the session's mode. Neither that mode nor a running turn
// changes whether the paired phone can submit prompts to the agent.
pub(super) fn access(store: Store, model: SessionModel) -> (Status, bool) {
    let (status, writable) = model
        .meta
        .with_untracked(|meta| (meta.status, store.is_agent_available(meta.provider)));
    let status = if status == SessionStatus::WaitingPermission
        || model.permission.with_untracked(Option::is_some)
    {
        Status::Approval
    } else if status == SessionStatus::Running {
        Status::Running
    } else if store.inner.with(|inner| {
        inner
            .runtime
            .get(&model.id)
            .is_some_and(|rt| rt.history_loading)
    }) {
        Status::Loading
    } else {
        Status::Idle
    };
    (status, writable)
}
