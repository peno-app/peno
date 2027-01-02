//! Event stream -> timeline (re-exported from `peno-daemon-api`).

pub use peno_daemon_api::agent::reducer::*;

#[cfg(test)]
use crate::agent::events::{AgentEvent, MessageAttachment, ToolImage};
#[cfg(test)]
mod tests;
