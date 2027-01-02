//! Scheduled automations: pure definitions and schedule helpers re-exported
//! from `peno-daemon` so UI previews share the scheduler's exact rules. The
//! daemon owns evaluation, persistence and run dispatch; the UI mirrors snapshots.

pub use peno_daemon_api::state::automations::model::*;
pub use peno_daemon_api::state::automations::schedule::{
    SchedulePreset, classify_cron, local_timezone, next_occurrence_ms, normalize_timezone,
    previous_occurrence_ms, validate_cron,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reexported_schedule_helpers_agree_with_daemon() {
        let base = 1_767_600_000_000u64; // 2026-01-15T00:00:00Z
        let next = next_occurrence_ms("0 9 * * *", "UTC", base).unwrap();
        assert_eq!(previous_occurrence_ms("0 9 * * *", "UTC", next), Ok(next));
        assert!(validate_cron("0 9 * * *").is_ok());
        assert_eq!(
            classify_cron("0 9 * * *"),
            Ok(SchedulePreset::Daily { hour: 9, minute: 0 })
        );
        assert_eq!(
            peno_daemon_api::state::next_occurrence_ms("0 9 * * *", "UTC", base),
            next_occurrence_ms("0 9 * * *", "UTC", base)
        );
    }
}
