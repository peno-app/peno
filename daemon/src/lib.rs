//! Local daemon for native-agent-ide.
//!
//! Owns harness processes, session state, approvals, persistence and the
//! outbound relay link. See `docs/architecture.md` for the design and
//! `protocol/frames.md` for the wire contract.

pub mod agent;
pub mod api;
pub mod approval;
pub mod link;
pub mod local;
pub mod session;
pub mod settings;
pub mod workspace;
