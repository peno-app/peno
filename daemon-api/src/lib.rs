//! Wire contract between `peno-daemon` and its local desktop client.
//!
//! This crate holds only protocol/endpoint/pairing DTOs and pure helpers so
//! clients can depend on the contract without pulling in the daemon's agent
//! adapters, tokio runtime, database or process management. Serialized shapes
//! are unchanged from the original `peno_daemon::local` definitions.

pub mod agent;
pub mod env_overrides;
pub mod host_name;
pub mod i18n;
pub mod local;
pub mod private_file;
pub mod process_tree;
pub mod provider;
pub mod proxy;
pub mod quota;
pub mod state;
pub mod transport;
#[cfg(windows)]
pub mod windows;

pub use peno_protocol::app::{AttachmentMeta, Command, View};
