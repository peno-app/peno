//! Relative and absolute wall-clock labels for message footers.

use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Datelike, Local, Timelike, Utc};

use crate::i18n::{chinese, tr};

const MINUTE_MS: i64 = 60_000;
const HOUR_MS: i64 = 60 * MINUTE_MS;
const DAY_MS: i64 = 24 * HOUR_MS;
const SEVEN_DAYS_MS: i64 = 7 * DAY_MS;

fn local_time(timestamp_ms: u64) -> Option<DateTime<Local>> {
    let utc = DateTime::<Utc>::from_timestamp_millis(timestamp_ms as i64)?;
    Some(utc.with_timezone(&Local))
}

/// Relative wording used while a message footer is shown, modeled on Cindy:
/// just now / minutes / hours / days, then a calendar date after a week.
pub(super) fn format_relative_message_time(created_at_ms: u64, now_ms: u64) -> String {
    let delta = now_ms as i64 - created_at_ms as i64;
    if delta < MINUTE_MS {
        return tr("just now", "刚刚");
    }
    if delta < HOUR_MS {
        let count = delta / MINUTE_MS;
        return if chinese() {
            format!("{count} 分钟前")
        } else if count == 1 {
            "1 minute ago".to_owned()
        } else {
            format!("{count} minutes ago")
        };
    }
    if delta < DAY_MS {
        let count = delta / HOUR_MS;
        return if chinese() {
            format!("{count} 小时前")
        } else if count == 1 {
            "1 hour ago".to_owned()
        } else {
            format!("{count} hours ago")
        };
    }
    if delta < SEVEN_DAYS_MS {
        let count = delta / DAY_MS;
        return if chinese() {
            format!("{count} 天前")
        } else if count == 1 {
            "1 day ago".to_owned()
        } else {
            format!("{count} days ago")
        };
    }
    let Some(created) = local_time(created_at_ms) else {
        return String::new();
    };
    let same_year = local_time(now_ms).is_some_and(|now| now.year() == created.year());
    let date = format!(
        "{:02}-{:02} {:02}:{:02}",
        created.month(),
        created.day(),
        created.hour(),
        created.minute()
    );
    if same_year {
        date
    } else {
        format!("{}-{date}", created.year())
    }
}

pub(super) fn format_clock_time(timestamp_ms: u64) -> String {
    let Some(local) = local_time(timestamp_ms) else {
        return String::new();
    };
    format!("{:02}:{:02}", local.hour(), local.minute())
}

pub(super) fn format_absolute_message_time(created_at_ms: u64) -> String {
    let Some(local) = local_time(created_at_ms) else {
        return String::new();
    };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        local.year(),
        local.month(),
        local.day(),
        local.hour(),
        local.minute(),
        local.second()
    )
}

pub(super) fn now_unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE_MS: u64 = 1_700_000_000_000;

    #[test]
    fn relative_labels_follow_cindy_thresholds() {
        assert_eq!(
            format_relative_message_time(BASE_MS, BASE_MS + 30_000),
            "just now"
        );
        assert_eq!(format_relative_message_time(BASE_MS, BASE_MS), "just now");
        assert_eq!(
            format_relative_message_time(BASE_MS, BASE_MS + MINUTE_MS as u64),
            "1 minute ago"
        );
        assert_eq!(
            format_relative_message_time(BASE_MS, BASE_MS + 5 * MINUTE_MS as u64),
            "5 minutes ago"
        );
        assert_eq!(
            format_relative_message_time(BASE_MS, BASE_MS + HOUR_MS as u64),
            "1 hour ago"
        );
        assert_eq!(
            format_relative_message_time(BASE_MS, BASE_MS + 3 * HOUR_MS as u64),
            "3 hours ago"
        );
        assert_eq!(
            format_relative_message_time(BASE_MS, BASE_MS + DAY_MS as u64),
            "1 day ago"
        );
        assert_eq!(
            format_relative_message_time(BASE_MS, BASE_MS + 3 * DAY_MS as u64),
            "3 days ago"
        );
    }

    #[test]
    fn old_messages_use_local_calendar_dates_and_absolute_tooltips() {
        let created = 1_700_000_000_000_u64;
        let local = local_time(created).expect("local time");
        assert_eq!(
            format_relative_message_time(created, created + 7 * DAY_MS as u64),
            local.format("%m-%d %H:%M").to_string()
        );
        let older = 1_600_000_000_000_u64;
        let old_local = local_time(older).expect("local time");
        assert_eq!(
            format_relative_message_time(older, created),
            old_local.format("%Y-%m-%d %H:%M").to_string()
        );
        assert_eq!(
            format_absolute_message_time(created),
            local.format("%Y-%m-%d %H:%M:%S").to_string()
        );
    }
}
