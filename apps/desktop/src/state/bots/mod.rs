//! Local bot definitions and default prompt documents. The daemon owns bot
//! storage, session creation and prompt assembly; the UI mirrors the catalog.

mod file;
mod model;

pub use model::{Bot, BotId, BotInput, BotSessionRef, BotSettingsTarget};

/// Longest slice of each Markdown document included in the preamble.
pub const BOT_DOC_MAX_CHARS: usize = 16_000;

pub fn default_bot_soul(name: &str, summary: &str) -> String {
    file::default_soul(name, summary)
}

pub fn default_bot_memory() -> String {
    file::default_memory()
}
