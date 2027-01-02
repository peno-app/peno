//! Agent integration: provider-neutral events and timeline, plus one module per
//! provider (`claude` today; `codex`, `pi`, ... later).

pub mod acp;
pub mod antigravity;
pub mod claude;
pub mod codebuddy;
pub mod codex;
pub mod commandcode;
pub use peno_daemon_api::agent::detect;
pub mod dsh;
pub mod events;
pub mod fx;
pub mod install;
pub mod opencode;
pub mod pi;
pub mod provider;
pub mod qoder;
pub mod reducer;
pub mod runtime;
pub mod timestamps;
pub mod title;
