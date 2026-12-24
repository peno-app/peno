//! Session state, event normalization, persistence and resync snapshots.
//!
//! The authoritative session state lives in the daemon's headless state store
//! (`crate::state`); this module exposes its public snapshot types for clients
//! and documents the ownership boundary.

pub use crate::state::snapshot::{
    ItemSnapshot, SessionSnapshot, StateSnapshot, TimelineItemData, WorkspaceSnapshot,
};
