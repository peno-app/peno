//! Local bot definitions and prompt helpers. The daemon owns bot storage and
//! session creation; the UI mirrors the catalog.

mod file;
mod model;
mod prompt;

pub use model::{Bot, BotId, BotInput, BotSessionRef, BotSettingsTarget};
pub use prompt::{BOT_DOC_MAX_CHARS, strip_bot_preamble};

pub const BOT_SUMMARY_MAX_CHARS: usize = 280;

pub fn default_bot_soul(name: &str, summary: &str) -> String {
    file::default_soul(name, summary)
}

pub fn default_bot_memory() -> String {
    file::default_memory()
}
