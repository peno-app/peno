//! Bot models come from `peno-daemon`; only the session locator that borrows
//! client-side workspace/session handles stays local.

pub use peno_daemon_api::state::bots::model::{Bot, BotId, BotInput, BotSettingsTarget};

/// A bot chat session found in one of its workspace's session lists.
#[derive(Clone, Copy, PartialEq)]
pub struct BotSessionRef {
    pub workspace: crate::state::WorkspaceModel,
    pub workspace_index: usize,
    pub entry: crate::state::SessionEntry,
    pub home: bool,
}
