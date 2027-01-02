//! Serializable state DTOs shared by the daemon and its local clients.

pub mod automations;
pub mod bots;
pub mod composer;
pub mod git;
pub mod model_log;
pub mod skills;
pub mod snapshot;
pub mod types;

pub type SessionId = u64;
pub type WorkspaceId = u64;

pub const DEFAULT_SIDEBAR_WIDTH: f32 = 244.0;
pub const MIN_SIDEBAR_WIDTH: f32 = 220.0;
pub const MAX_SIDEBAR_WIDTH: f32 = 520.0;

pub fn clamp_sidebar_width(width: f32) -> f32 {
    if width.is_finite() {
        width.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH)
    } else {
        DEFAULT_SIDEBAR_WIDTH
    }
}

pub use automations::{
    Automation, AutomationId, AutomationInput, AutomationRun, AutomationRunId,
    AutomationRunStatus, AutomationRunTrigger, SchedulePreset, classify_cron, local_timezone,
    next_occurrence_ms, normalize_timezone, previous_occurrence_ms, validate_cron,
};
pub use bots::{
    BOT_DOC_MAX_CHARS, Bot, BotId, BotInput, BotSettingsTarget, default_bot_memory,
    default_bot_soul, strip_bot_preamble,
};
pub use git::GitCheckout;
pub use types::*;
