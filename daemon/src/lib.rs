//! Local daemon for native-agent-ide.
//!
//! Owns the persistent mobile host link: pairing credentials, relay
//! reconnection and push wake requests. The desktop UI connects over local
//! IPC and bridges workspace session commands/snapshots; harness processes
//! and session state still live in the desktop process in this stage.

pub mod agent;
pub mod api;
pub mod approval;
pub mod link;
pub mod local;
pub mod server;
pub mod session;
pub mod settings;
pub mod state;
pub mod workspace;
