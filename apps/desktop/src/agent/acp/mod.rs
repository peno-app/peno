//! Shared Agent Client Protocol (ACP) support.
//!
//! Qoder, CodeBuddy and Antigravity expose an ACP server over stdio
//! (`qodercli --acp`, `codebuddy --acp`, `agy acp`). This module holds the
//! protocol lines and the stdout decoder; each provider only supplies
//! command/args, session directory encoding and small quirks.

pub mod adapter;
mod parse;
pub mod protocol;

pub use adapter::{AcpAdapter, AcpFlavor};
