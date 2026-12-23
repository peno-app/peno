//! Pure due/catch-up decisions for one scheduler tick. Time is injected so
//! the rules can be tested without sleeping.

use super::model::Automation;
use super::schedule;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DueDecision {
    NotDue,
    /// Run the newest occurrence and advance to `next_run_at`.
    Run {
        scheduled_for: u64,
        next_run_at: u64,
    },
    /// The occurrence was missed beyond its grace window: record a skip and
    /// advance to `next_run_at`.
    Skip {
        scheduled_for: u64,
        next_run_at: u64,
    },
    /// Stored schedule no longer parses; the automation should be disabled.
    Invalid,
}

pub fn decide_due(automation: &Automation, now_ms: u64) -> DueDecision {
    if !automation.enabled || automation.next_run_at > now_ms {
        return DueDecision::NotDue;
    }
    let grace_ms = u64::from(automation.missed_run_grace_minutes) * 60_000;
    let Ok(scheduled_for) =
        schedule::previous_occurrence_ms(&automation.cron, &automation.timezone, now_ms)
    else {
        return DueDecision::Invalid;
    };
    let Ok(next_run_at) =
        schedule::next_occurrence_ms(&automation.cron, &automation.timezone, now_ms)
    else {
        return DueDecision::Invalid;
    };
    if now_ms.saturating_sub(scheduled_for) <= grace_ms {
        DueDecision::Run {
            scheduled_for,
            next_run_at,
        }
    } else {
        DueDecision::Skip {
            scheduled_for,
            next_run_at,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::automations::model::DEFAULT_MISSED_RUN_GRACE_MINUTES;

    fn utc_ms(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> u64 {
        chrono::NaiveDate::from_ymd_opt(year, month, day)
            .unwrap()
            .and_hms_opt(hour, minute, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis() as u64
    }

    fn automation(next_run_at: u64) -> Automation {
        Automation {
            id: 1,
            name: "Daily triage".into(),
            prompt: "triage".into(),
            workspace_path: "/tmp/project".into(),
            provider: "claude".into(),
            model: None,
            effort: None,
            permission_mode: "ask".into(),
            cron: "0 9 * * *".into(),
            timezone: "UTC".into(),
            enabled: true,
            missed_run_grace_minutes: DEFAULT_MISSED_RUN_GRACE_MINUTES,
            next_run_at,
            last_run_at: None,
            created_at: 0,
            updated_at: 0,
        }
    }

    #[test]
    fn disabled_or_future_is_not_due() {
        let mut item = automation(utc_ms(2026, 1, 15, 9, 0));
        assert_eq!(
            decide_due(&item, utc_ms(2026, 1, 15, 8, 59)),
            DueDecision::NotDue
        );
        item.enabled = false;
        assert_eq!(
            decide_due(&item, utc_ms(2026, 1, 15, 9, 1)),
            DueDecision::NotDue
        );
    }

    #[test]
    fn due_occurrence_runs_within_grace() {
        let item = automation(utc_ms(2026, 1, 15, 9, 0));
        assert_eq!(
            decide_due(&item, utc_ms(2026, 1, 15, 9, 10)),
            DueDecision::Run {
                scheduled_for: utc_ms(2026, 1, 15, 9, 0),
                next_run_at: utc_ms(2026, 1, 16, 9, 0),
            }
        );
    }

    #[test]
    fn missed_occurrence_beyond_grace_is_skipped_once() {
        let item = automation(utc_ms(2026, 1, 15, 9, 0));
        // Two days late: the newest occurrence (today 09:00) is also beyond
        // grace, so the stale backlog collapses into one skip.
        let now = utc_ms(2026, 1, 17, 10, 0);
        assert_eq!(
            decide_due(&item, now),
            DueDecision::Skip {
                scheduled_for: utc_ms(2026, 1, 17, 9, 0),
                next_run_at: utc_ms(2026, 1, 18, 9, 0),
            }
        );
    }

    #[test]
    fn recently_missed_occurrence_catches_up_once() {
        let item = automation(utc_ms(2026, 1, 15, 9, 0));
        // App was closed for a day and reopened at 09:05: yesterday's and
        // today's occurrences collapse into one catch-up of the newest.
        let now = utc_ms(2026, 1, 16, 9, 5);
        assert_eq!(
            decide_due(&item, now),
            DueDecision::Run {
                scheduled_for: utc_ms(2026, 1, 16, 9, 0),
                next_run_at: utc_ms(2026, 1, 17, 9, 0),
            }
        );
    }

    #[test]
    fn invalid_schedule_is_reported() {
        let mut item = automation(0);
        item.cron = "bad".into();
        assert_eq!(decide_due(&item, 1_000), DueDecision::Invalid);
    }
}
