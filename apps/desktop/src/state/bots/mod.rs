//! Bot definitions and default prompt documents re-exported from `peno-daemon`.
//! The daemon owns bot storage, session creation and prompt assembly; the UI
//! mirrors the catalog.

mod model;

pub use model::{Bot, BotId, BotInput, BotSessionRef, BotSettingsTarget};
pub use peno_daemon_api::state::bots::{BOT_DOC_MAX_CHARS, default_bot_memory, default_bot_soul};
