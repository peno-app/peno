//! Engine-thread projection of one desktop workspace. The phone has its own selection;
//! neither selecting a conversation nor sending a prompt goes through the local composer.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::path::Path;

use crate::agent::reducer::{
    NoticeTone as DesktopTone, ToolStatus as DesktopToolStatus,
};
use relay_probe::app::{
    Capabilities, Command, Decision, Interaction, MAX_FRAME_BYTES, MAX_PROMPT_BYTES, Message,
    NoticeTone, Problem, Session, Status, ToolStatus, View,
};

use super::{
    ItemData, PermissionDecision, PermissionMode, ProviderKind, SessionId, SessionModel,
    SessionStatus, Store, WorkspaceId, WorkspaceModel, provider, tool_input_summary,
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
            Command::History { session, before } => {
                let Some(model) = member(workspace, session).filter(|_| self.open == Some(session))
                else {
                    return MISSING;
                };
                return history(model, before);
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
const HEADER_BYTES: usize = 1024;
const _: () = assert!(HEADER_BYTES + MAX_SESSIONS * (128 + 6 * MAX_LABEL_CHARS) <= MAX_FRAME_BYTES);
// Structured message frames reserve metadata for each entry and a larger
// conversation header (session, interaction, capabilities, envelope).
const MESSAGE_OVERHEAD: usize = 192;
const CONVERSATION_HEADER: usize = 2048;
const TEXT_BUDGET: usize = MAX_FRAME_BYTES - CONVERSATION_HEADER;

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

// Walk from the streaming end, charging JSON escapes without allocating an
// encoded copy. The remaining frame budget bounds one item's text.
fn message_tail<'a>(text: &'a str, remaining: &mut usize) -> &'a str {
    let mut budget = *remaining;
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

fn tool_status(status: DesktopToolStatus) -> ToolStatus {
    match status {
        DesktopToolStatus::Running => ToolStatus::Running,
        DesktopToolStatus::AwaitingPermission => ToolStatus::AwaitingPermission,
        DesktopToolStatus::Denied => ToolStatus::Denied,
        DesktopToolStatus::Done => ToolStatus::Done,
        DesktopToolStatus::Failed => ToolStatus::Failed,
        DesktopToolStatus::Interrupted => ToolStatus::Interrupted,
    }
}

fn notice_tone(tone: DesktopTone) -> NoticeTone {
    match tone {
        DesktopTone::Info => NoticeTone::Info,
        DesktopTone::Warning => NoticeTone::Warning,
        DesktopTone::Error => NoticeTone::Error,
    }
}

enum Built {
    Message(Message),
    Skip,
    Full,
}

fn build_message(
    index: usize,
    data: &ItemData,
    remaining: &mut usize,
    truncated: &mut bool,
) -> Built {
    let included = match data {
        ItemData::User { text, .. } => !text.trim().is_empty(),
        ItemData::Assistant { text, streaming } => !text.trim().is_empty() || *streaming,
        ItemData::Thinking { text, streaming, .. } => !text.trim().is_empty() || *streaming,
        ItemData::Tool(_) => true,
        ItemData::Notice { text, .. } => !text.trim().is_empty(),
        ItemData::TurnResult(turn) => turn.note.as_deref().is_some_and(|note| !note.trim().is_empty()),
    };
    if !included {
        return Built::Skip;
    }
    if *remaining < MESSAGE_OVERHEAD {
        return Built::Full;
    }
    *remaining -= MESSAGE_OVERHEAD;
    let id = index as u64 + 1;
    let message = match data {
        ItemData::User { text, .. } => Message::User {
            id,
            text: clipped(text, remaining, truncated),
        },
        ItemData::Assistant { text, streaming } => Message::Assistant {
            id,
            text: clipped(text, remaining, truncated),
            streaming: *streaming,
        },
        ItemData::Thinking {
            text,
            streaming,
            duration_ms,
            ..
        } => Message::Thinking {
            id,
            text: clipped(text, remaining, truncated),
            streaming: *streaming,
            duration_ms: *duration_ms,
        },
        ItemData::Tool(tool) => Message::Tool {
            id,
            name: label(&tool.name, truncated),
            summary: tool_input_summary(&tool.name, &tool.input),
            status: tool_status(tool.status),
            output: tool
                .result
                .as_deref()
                .filter(|output| !output.trim().is_empty())
                .map(|output| clipped(output, remaining, truncated)),
        },
        ItemData::Notice { text, tone } => Message::Notice {
            id,
            text: clipped(text, remaining, truncated),
            tone: notice_tone(*tone),
        },
        ItemData::TurnResult(turn) => {
            let text = turn.note.as_deref().unwrap_or_default();
            Message::Notice {
                id,
                text: clipped(text, remaining, truncated),
                tone: if turn.is_error {
                    NoticeTone::Error
                } else {
                    NoticeTone::Info
                },
            }
        }
    };
    Built::Message(message)
}

fn clipped(text: &str, remaining: &mut usize, truncated: &mut bool) -> String {
    let tail = message_tail(text, remaining);
    *truncated |= tail.len() < text.len();
    tail.to_owned()
}

fn page(
    model: SessionModel,
    indices: impl Iterator<Item = usize>,
    remaining: &mut usize,
    truncated: &mut bool,
) -> (Vec<Message>, bool) {
    let mut messages = Vec::new();
    let mut has_more = false;
    model.items.with_untracked(|items| {
        for index in indices {
            let Some(slot) = items.get(index) else {
                continue;
            };
            match slot
                .data
                .with_untracked(|data| build_message(index, data, remaining, truncated))
            {
                Built::Message(message) => messages.push(message),
                Built::Skip => {}
                Built::Full => {
                    has_more = true;
                    break;
                }
            }
        }
    });
    messages.reverse();
    (messages, has_more)
}

fn conversation(store: Store, model: SessionModel) -> View {
    let mut truncated = false;
    let session = summary(store, model, &mut truncated);
    let count = model.items.with_untracked(Vec::len);
    let mut remaining = TEXT_BUDGET;
    let (messages, has_more) = page(model, (0..count).rev(), &mut remaining, &mut truncated);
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
        has_more,
        truncated,
        capabilities: CAPABILITIES,
    }
}

fn history(model: SessionModel, before: u64) -> View {
    let count = model.items.with_untracked(Vec::len);
    let end = (before.saturating_sub(1) as usize).min(count);
    let mut truncated = false;
    let mut remaining = TEXT_BUDGET;
    let (messages, has_more) = page(model, (0..end).rev(), &mut remaining, &mut truncated);
    View::History {
        session: model.id,
        messages,
        has_more,
        truncated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::reducer::ToolItem;

    #[test]
    fn builds_structured_tool_messages() {
        let item = ItemData::Tool(ToolItem {
            tool_use_id: "tool_1".into(),
            name: "Bash".into(),
            input: serde_json::json!({"command": "cargo test"}),
            status: DesktopToolStatus::Done,
            result: Some("ok".into()),
            images: Vec::new(),
            is_error: false,
        });
        let mut remaining = 2_000;
        let mut truncated = false;
        let Built::Message(message) = build_message(4, &item, &mut remaining, &mut truncated)
        else {
            panic!("tool message was skipped");
        };
        assert!(matches!(
            message,
            Message::Tool { id: 5, status: ToolStatus::Done, .. }
        ));
        let Message::Tool {
            name,
            summary,
            output,
            ..
        } = message
        else {
            unreachable!();
        };
        assert_eq!(name, "Bash");
        assert_eq!(summary, "cargo test");
        assert_eq!(output.as_deref(), Some("ok"));
        assert!(!truncated);
    }

    #[test]
    fn clips_long_text_to_remaining_frame_budget() {
        let item = ItemData::Assistant {
            text: "x".repeat(400),
            streaming: false,
        };
        let mut remaining = 250;
        let mut truncated = false;
        let Built::Message(message) = build_message(0, &item, &mut remaining, &mut truncated)
        else {
            panic!("assistant message was skipped");
        };
        let Message::Assistant { id, text, streaming } = message else {
            panic!("wrong message kind");
        };
        assert_eq!(id, 1);
        assert!(!streaming);
        assert_eq!(text.len(), 58);
        assert!(truncated);
        assert!(remaining < MESSAGE_OVERHEAD);
    }
}
