//! Schedules in the interface language, and local times.

use crate::i18n::tr;
use crate::state::{SchedulePreset, classify_cron};

pub(crate) fn describe_cron(cron: &str) -> String {
    match classify_cron(cron) {
        Ok(SchedulePreset::Hourly { minute: 0 }) => tr("Every hour", "每小时"),
        Ok(SchedulePreset::Hourly { minute }) => {
            if crate::i18n::chinese() {
                format!("每小时第 {minute} 分")
            } else {
                format!("Every hour at minute {minute}")
            }
        }
        Ok(SchedulePreset::Daily { hour, minute }) => {
            format!("{} {hour:02}:{minute:02}", tr("Daily at", "每天"))
        }
        Ok(SchedulePreset::Weekdays { hour, minute }) => {
            format!("{} {hour:02}:{minute:02}", tr("Weekdays at", "工作日"))
        }
        Ok(SchedulePreset::Weekly {
            weekday,
            hour,
            minute,
        }) => {
            if crate::i18n::chinese() {
                format!("每{} {hour:02}:{minute:02}", weekday_label(weekday))
            } else {
                format!("Every {} at {hour:02}:{minute:02}", weekday_label(weekday))
            }
        }
        _ => cron.to_owned(),
    }
}

fn weekday_label(day: u8) -> String {
    match day % 7 {
        0 => tr("Sunday", "周日"),
        1 => tr("Monday", "周一"),
        2 => tr("Tuesday", "周二"),
        3 => tr("Wednesday", "周三"),
        4 => tr("Thursday", "周四"),
        5 => tr("Friday", "周五"),
        _ => tr("Saturday", "周六"),
    }
}

pub(crate) fn format_local_ms(ms: u64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_millis_opt(i64::try_from(ms).unwrap_or_default())
        .single()
        .map(|time| time.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}
