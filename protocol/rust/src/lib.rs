//! Wire contract shared by the daemon, desktop UI, relay control layer and
//! mobile clients. `protocol/frames.md` is the source of truth; this crate
//! mirrors it for Rust consumers.

pub mod app;
pub mod link;
