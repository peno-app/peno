//! Wire contract shared by the daemon, desktop UI, relay control layer and
//! mobile clients. `protocol/frames.md` is the source of truth; this crate
//! mirrors it for Rust consumers.

pub mod app;
pub mod envelope;

/// Version carried in the hello handshake and negotiated between peers.
pub const PROTOCOL_VERSION: u16 = 1;
