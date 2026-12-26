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
pub mod i18n;
pub mod link;
mod link_state;
pub mod local;
mod power;
pub mod proxy;
pub mod quota;
pub mod server;
pub mod session;
pub mod settings;
pub mod state;
pub mod workspace;
