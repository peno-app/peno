//! Harness adapters: one subpackage per provider (`claude`, `pi`, `codex`,
//! `qoder`, `codebuddy`) plus the shared `acp` module. Each adapter decodes
//! its CLI's wire protocol into normalized events; provider details stay
//! sealed inside this module.

pub mod acp;
pub mod claude;
pub mod codebuddy;
pub mod codex;
pub mod pi;
pub mod qoder;
