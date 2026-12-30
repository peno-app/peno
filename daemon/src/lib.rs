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
pub mod host_name;
pub mod i18n;
pub mod link;
mod link_state;
pub mod local;
mod power;
pub mod private_file;
pub mod process_tree;
pub mod proxy;
pub mod quota;
pub mod server;
pub mod session;
pub mod settings;
pub mod state;
#[cfg(test)]
pub(crate) mod test_support;
#[cfg(windows)]
pub mod windows;
pub mod workspace;
