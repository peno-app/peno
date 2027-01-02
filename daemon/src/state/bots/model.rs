//! Bot data models (re-exported from `peno-daemon-api`).

pub use peno_daemon_api::state::bots::model::*;

/// A bot chat session found in one of its workspace's session lists.
#[derive(Clone, Copy, PartialEq)]
pub struct BotSessionRef {
    pub workspace: crate::state::WorkspaceModel,
    pub workspace_index: usize,
    pub entry: crate::state::SessionEntry,
    pub home: bool,
}
