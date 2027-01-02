//! Local daemon for peno.
//!
//! Owns agent processes, authoritative session state and persistence, the
//! persistent mobile host link, pairing credentials and relay reconnection.
//! Desktop and mobile clients connect over local IPC / the relay link.

pub mod agent;
pub mod api;
pub mod approval;
pub mod compat;
pub mod env_overrides;
pub use peno_daemon_api::{host_name, private_file, proxy};
pub mod i18n;
pub mod link;
mod link_state;
pub mod local;
mod power;
pub mod process_tree;
pub mod quota;
pub mod server;
pub mod session;
pub mod settings;
pub mod state;
#[cfg(test)]
pub(crate) mod test_support;
#[cfg(windows)]
pub use peno_daemon_api::windows;
pub mod workspace;
