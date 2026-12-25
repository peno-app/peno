//! Engine-thread projection of the workspace index. The phone has its own selection;
//! neither selecting a conversation nor sending a prompt goes through the local composer.

use std::cell::RefCell;

use peno_relay_probe::app::{Capabilities, Problem, View};

use super::{SessionId, WorkspaceId};

mod attachments;
mod command;
mod conversation;
mod usage;
mod view;

#[cfg(test)]
mod tests;

use attachments::IncomingAttachments;

/// Cache misses too: repeated phone snapshots must not reopen the same transcript.
pub(super) enum HistoryPreview {
    Unread,
    Loading,
    Ready(Option<String>),
}

pub(crate) struct SharedWorkspace {
    id: WorkspaceId,
    open: Option<SessionId>,
    // A directory subscription lasts until an explicit single-workspace list request.
    listed_workspaces: Option<std::collections::HashSet<WorkspaceId>>,
    incoming: RefCell<IncomingAttachments>,
}

const MISSING: View = View::Error {
    reason: Problem::Missing,
};

const CAPABILITIES: Capabilities = Capabilities {
    stop: true,
    approvals: true,
    allow_always: true,
    queue: true,
    controls: true,
    manage: true,
    attachments: true,
    skills: true,
    quotas: true,
};

impl SharedWorkspace {
    pub(crate) fn bind_workspace(&mut self, id: WorkspaceId) {
        self.id = id;
        self.open = None;
        self.listed_workspaces = None;
        self.incoming.borrow_mut().clear();
    }

    pub(crate) fn workspace_id(&self) -> WorkspaceId {
        self.id
    }

    pub(crate) fn new(id: WorkspaceId) -> Self {
        Self {
            id,
            open: None,
            listed_workspaces: None,
            incoming: RefCell::default(),
        }
    }
}
