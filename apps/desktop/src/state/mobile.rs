//! Engine-thread projection of one desktop workspace. The phone has its own selection;
//! neither selecting a conversation nor sending a prompt goes through the local composer.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::path::Path;

use relay_probe::app::{
    Capabilities, Command, Decision, Interaction, MAX_FRAME_BYTES, MAX_PROMPT_BYTES, Message,
    Problem, Role, Session, Status, View,
};

use super::{
    ItemData, PermissionDecision, PermissionMode, ProviderKind, SessionId, SessionModel,
    SessionStatus, Store, WorkspaceId, WorkspaceModel, provider,
};

pub(crate) struct SharedWorkspace {
    id: WorkspaceId,
    open: Option<SessionId>,
}

const MISSING: View = View::Error {
    reason: Problem::Missing,
};

const CAPABILITIES: Capabilities = Capabilities {
    stop: true,
    approvals: true,
    allow_always: true,
};

impl SharedWorkspace {
    pub(crate) fn new(id: WorkspaceId) -> Self {
        Self { id, open: None }
    }

    pub(crate) fn dispatch(&mut self, store: Store, command: Command) -> View {
        let Some(workspace) = store.workspace_by_id(self.id) else {
            return MISSING;
        };
        match command {
            Command::List {} => self.open = None,
            Command::New {} => {
                let Some(kind) = new_agent(store) else {
                    return View::Error {
                        reason: Problem::NoAgent,
                    };
                };
                self.open = Some(store.new_session_in(workspace, kind).id);
            }
            Command::Open { session } => {
                if member(workspace, session).is_none() {
                    return MISSING;
                }
                store.ensure_history_loaded(session);
                self.open = Some(session);
            }
            Command::Send { session, text } => {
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
                if status != Status::Idle || !store.send_message(session, &text) {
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
        }
        self.snapshot(store)
    }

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

// Never resolve a client-supplied ID against the global runtime map alone.
fn member(workspace: WorkspaceModel, id: SessionId) -> Option<SessionModel> {
    workspace.sessions.with_untracked(|entries| {
        entries
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| entry.model)
    })
}

fn supports_ask(kind: ProviderKind) -> bool {
    provider::provider(kind)
        .permission_modes()
        .contains(&PermissionMode::Ask)
}

fn new_agent(store: Store) -> Option<ProviderKind> {
    let mut available = store.selectable_agents();
    available.retain(|&kind| {
        supports_ask(kind)
            && provider::provider(kind).default_permission_mode() == PermissionMode::Ask
    });
    store
        .default_agent_signal()
        .get_untracked()
        .filter(|kind| available.contains(kind))
        .or_else(|| available.first().copied())
}

// Writability describes policy, not whether the current turn is still running.
fn access(store: Store, model: SessionModel) -> (Status, bool) {
    let (status, writable) = model.meta.with_untracked(|meta| {
        let writable = meta.permission_mode == PermissionMode::Ask
            && supports_ask(meta.provider)
            && store.is_agent_available(meta.provider);
        (meta.status, writable)
    });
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

// Compact JSON, including a u64::MAX reply: reserve 1 KiB for the Update and
// workspace or conversation header, 128 bytes per session excluding its title,
// and 64 per message excluding text. A label scalar costs at most six bytes.
const MAX_LABEL_CHARS: usize = 80;
const MAX_SESSIONS: usize = 96;
const MAX_MESSAGES: usize = 96;
const HEADER_BYTES: usize = 1024;
const _: () = assert!(HEADER_BYTES + MAX_SESSIONS * (128 + 6 * MAX_LABEL_CHARS) <= MAX_FRAME_BYTES);
const TEXT_BUDGET: usize = MAX_FRAME_BYTES - HEADER_BYTES - 64 * MAX_MESSAGES;

fn label(text: &str, truncated: &mut bool) -> String {
    let out: String = text.chars().take(MAX_LABEL_CHARS).collect();
    *truncated |= out.len() < text.len();
    out
}

fn summary(store: Store, model: SessionModel, truncated: &mut bool) -> Session {
    let (status, writable) = access(store, model);
    model.meta.with_untracked(|meta| Session {
        id: model.id,
        title: label(&meta.title, truncated),
        agent: meta.provider.display_name().to_owned(),
        status,
        writable,
    })
}

fn sessions(store: Store, workspace: WorkspaceModel) -> View {
    let mut truncated = false;
    let name = workspace.name.get_untracked();
    let path = workspace.path.get_untracked();
    let name = name
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| Path::new(path.as_str()).file_name()?.to_str())
        .unwrap_or("/");
    let sessions = workspace.sessions.with_untracked(|entries| {
        // Keep only the latest activity keys; don't copy or sort all session models on each poll.
        let mut latest = BinaryHeap::new();
        for (index, entry) in entries.iter().enumerate() {
            let updated = entry.model.meta.with_untracked(|meta| meta.updated_at);
            latest.push(Reverse((updated, index)));
            if latest.len() > MAX_SESSIONS {
                latest.pop();
                truncated = true;
            }
        }
        latest
            .into_sorted_vec()
            .into_iter()
            .map(|Reverse((_, index))| summary(store, entries[index].model, &mut truncated))
            .collect()
    });
    View::Sessions {
        workspace: label(name, &mut truncated),
        agent: new_agent(store).map(|kind| kind.display_name().to_owned()),
        sessions,
        truncated,
        capabilities: CAPABILITIES,
    }
}

fn readable(data: &ItemData) -> Option<(Role, &str)> {
    let (role, text) = match data {
        ItemData::User { text, .. } => (Role::User, text.as_str()),
        ItemData::Assistant { text, .. } => (Role::Assistant, text.as_str()),
        ItemData::Tool(tool) => (Role::Tool, tool.name.as_str()),
        ItemData::Notice { text, .. } => (Role::Notice, text.as_str()),
        ItemData::TurnResult(turn) => (Role::Notice, turn.note.as_deref()?),
        ItemData::Thinking { .. } => return None,
    };
    (!text.trim().is_empty()).then_some((role, text))
}

// Walk from the streaming end, charging JSON escapes without allocating an
// encoded copy. Limit any one response so its preceding prompt can still fit.
fn message_tail<'a>(text: &'a str, remaining: &mut usize) -> &'a str {
    let mut budget = (*remaining).min(24 * 1024);
    let mut start = text.len();
    for ch in text.chars().rev() {
        let cost = match ch {
            '"' | '\\' | '\n' | '\r' | '\t' | '\u{08}' | '\u{0c}' => 2,
            '\0'..='\u{1f}' => 6,
            _ => ch.len_utf8(),
        };
        if cost > budget {
            break;
        }
        budget -= cost;
        *remaining -= cost;
        start -= ch.len_utf8();
    }
    &text[start..]
}

fn conversation(store: Store, model: SessionModel) -> View {
    let mut truncated = false;
    let session = summary(store, model, &mut truncated);
    let mut remaining = TEXT_BUDGET;
    let mut messages = Vec::new();
    model.items.with_untracked(|items| {
        for (index, slot) in items.iter().enumerate().rev() {
            let full = slot.data.with_untracked(|data| {
                let Some((role, text)) = readable(data) else {
                    return false;
                };
                if messages.len() == MAX_MESSAGES || remaining < 6 {
                    return true;
                }
                let tail = message_tail(text, &mut remaining);
                truncated |= tail.len() < text.len();
                messages.push(Message {
                    id: index as u64 + 1,
                    role,
                    text: tail.to_owned(),
                });
                false
            });
            if full {
                truncated = true;
                break;
            }
        }
    });
    messages.reverse();
    let interaction = model
        .permission
        .with_untracked(|pending| pending.as_ref().map(|pending| Interaction::Approval {
            request_id: pending.request_id.clone(),
            tool: pending.tool_name.clone(),
            summary: pending.summary.clone(),
        }));
    View::Conversation {
        session,
        messages,
        interaction,
        truncated,
        capabilities: CAPABILITIES,
    }
}
