//! Engine-thread projection of one desktop workspace. The phone has its own selection;
//! neither selecting a conversation nor sending a prompt goes through the local composer.

use std::cell::RefCell;

use peno_relay_probe::app::{Capabilities, Problem, View};

use super::{SessionId, WorkspaceId};

mod attachments;
mod command;
mod conversation;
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
    listing_workspaces: bool,
    listed_workspaces: std::collections::HashSet<WorkspaceId>,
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
};

impl SharedWorkspace {
    pub(crate) fn workspace_id(&self) -> WorkspaceId {
        self.id
    }

    pub(crate) fn new(id: WorkspaceId) -> Self {
        Self {
            id,
            open: None,
            listing_workspaces: false,
            listed_workspaces: Default::default(),
            incoming: RefCell::default(),
        }
    }
}
