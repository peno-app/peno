//! Scheduled automations: pure definitions and schedule helpers. The daemon
//! owns evaluation, persistence and run dispatch; the UI mirrors snapshots.

mod due;
mod file;
mod model;
mod schedule;

pub use due::DueDecision;
pub use file::AUTOMATIONS_FILE;
pub use model::*;
pub use schedule::{
    SchedulePreset, classify_cron, local_timezone, next_occurrence_ms, normalize_timezone,
    validate_cron,
};
