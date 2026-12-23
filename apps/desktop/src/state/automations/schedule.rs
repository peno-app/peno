//! Cron parsing, preset detection and timezone-aware occurrence math.

use std::str::FromStr;

use chrono::{DateTime, TimeZone, Utc};
use chrono_tz::Tz;
use croner::Cron;

/// The system timezone as an IANA name, falling back to UTC.
pub fn local_timezone() -> String {
    iana_time_zone::get_timezone()
        .ok()
        .filter(|name| name.parse::<Tz>().is_ok())
        .unwrap_or_else(|| "UTC".to_owned())
}

/// IANA timezone name, or UTC when unknown.
pub fn normalize_timezone(name: &str) -> String {
    if name.parse::<Tz>().is_ok() {
        name.to_owned()
    } else {
        "UTC".to_owned()
    }
}

fn zone(name: &str) -> Tz {
    name.parse::<Tz>().unwrap_or(Tz::UTC)
}

fn parse_cron(cron: &str) -> Result<Cron, String> {
    let canonical = cron.split_whitespace().collect::<Vec<_>>().join(" ");
    if canonical.split(' ').count() != 5 {
        return Err(
            "Cron must have 5 fields: minute hour day-of-month month day-of-week".to_owned(),
        );
    }
    Cron::from_str(&canonical).map_err(|error| error.to_string())
}

/// Validate a 5-field cron expression.
pub fn validate_cron(cron: &str) -> Result<(), String> {
    parse_cron(cron).map(|_| ())
}

fn millis_to_utc(ms: u64) -> Result<DateTime<Utc>, String> {
    let ms = i64::try_from(ms).map_err(|_| "Timestamp out of range".to_owned())?;
    Utc.timestamp_millis_opt(ms)
        .single()
        .ok_or_else(|| "Invalid timestamp".to_owned())
}

/// First occurrence strictly after `after_ms`, in Unix milliseconds UTC.
pub fn next_occurrence_ms(cron: &str, timezone: &str, after_ms: u64) -> Result<u64, String> {
    let cron = parse_cron(cron)?;
    let after = millis_to_utc(after_ms)?.with_timezone(&zone(timezone));
    let next = cron
        .find_next_occurrence(&after, false)
        .map_err(|error| error.to_string())?;
    Ok(next.with_timezone(&Utc).timestamp_millis().max(0) as u64)
}

/// Latest occurrence at or before `at_ms`, in Unix milliseconds UTC.
pub fn previous_occurrence_ms(
    cron: &str,
    timezone: &str,
    at_ms: u64,
) -> Result<u64, String> {
    let cron = parse_cron(cron)?;
    let at = millis_to_utc(at_ms)?.with_timezone(&zone(timezone));
    let previous = cron
        .find_previous_occurrence(&at, true)
        .map_err(|error| error.to_string())?;
    Ok(previous.with_timezone(&Utc).timestamp_millis().max(0) as u64)
}

/// Preset schedules offered by the editor, plus arbitrary custom cron.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SchedulePreset {
    Hourly {
        minute: u8,
    },
    Daily {
        hour: u8,
        minute: u8,
    },
    Weekdays {
        hour: u8,
        minute: u8,
    },
    Weekly {
        weekday: u8,
        hour: u8,
        minute: u8,
    },
    Custom,
}

impl SchedulePreset {
    pub fn to_cron(self) -> Option<String> {
        match self {
            SchedulePreset::Hourly { minute } => Some(format!("{minute} * * * *")),
            SchedulePreset::Daily { hour, minute } => {
                Some(format!("{minute} {hour} * * *"))
            }
            SchedulePreset::Weekdays { hour, minute } => {
                Some(format!("{minute} {hour} * * 1-5"))
            }
            SchedulePreset::Weekly {
                weekday,
                hour,
                minute,
            } => Some(format!("{minute} {hour} * * {weekday}")),
            SchedulePreset::Custom => None,
        }
    }
}

fn number(token: &str) -> Option<u8> {
    if token.is_empty() || !token.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    token.parse::<u8>().ok()
}

fn time_of(hour: Option<u8>, minute: Option<u8>) -> Option<(u8, u8)> {
    let hour = hour?;
    let minute = minute?;
    (hour <= 23 && minute <= 59).then_some((hour, minute))
}

/// Classify a cron expression as one of the editor presets, or `Custom`.
pub fn classify_cron(cron: &str) -> Result<SchedulePreset, String> {
    validate_cron(cron)?;
    let canonical = cron.split_whitespace().collect::<Vec<_>>().join(" ");
    let fields: Vec<&str> = canonical.split(' ').collect();
    if fields.len() != 5 {
        return Ok(SchedulePreset::Custom);
    }
    let (minute_field, hour_field, dom, month, dow) =
        (fields[0], fields[1], fields[2], fields[3], fields[4]);
    if dom != "*" || month != "*" {
        return Ok(SchedulePreset::Custom);
    }
    if hour_field == "*" && dow == "*" {
        return Ok(number(minute_field)
            .filter(|minute| *minute <= 59)
            .map(|minute| SchedulePreset::Hourly { minute })
            .unwrap_or(SchedulePreset::Custom));
    }
    let Some((hour, minute)) = time_of(number(hour_field), number(minute_field)) else {
        return Ok(SchedulePreset::Custom);
    };
    if dow == "*" {
        return Ok(SchedulePreset::Daily { hour, minute });
    }
    if dow == "1-5" {
        return Ok(SchedulePreset::Weekdays { hour, minute });
    }
    if let Some(weekday) = number(dow).filter(|weekday| *weekday <= 6) {
        return Ok(SchedulePreset::Weekly {
            weekday,
            hour,
            minute,
        });
    }
    Ok(SchedulePreset::Custom)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc_ms(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> u64 {
        chrono::NaiveDate::from_ymd_opt(year, month, day)
            .unwrap()
            .and_hms_opt(hour, minute, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis() as u64
    }

    #[test]
    fn validates_five_field_cron() {
        assert!(validate_cron("0 9 * * *").is_ok());
        assert!(validate_cron("*/15 * * * 1-5").is_ok());
        assert!(validate_cron("0 9 * *").is_err());
        assert!(validate_cron("not a cron").is_err());
        assert!(validate_cron("61 * * * *").is_err());
    }

    #[test]
    fn computes_next_and_previous_occurrences() {
        let base = utc_ms(2026, 1, 15, 8, 30);
        assert_eq!(
            next_occurrence_ms("0 9 * * *", "UTC", base),
            Ok(utc_ms(2026, 1, 15, 9, 0))
        );
        // Strictly after the exact occurrence.
        assert_eq!(
            next_occurrence_ms("0 9 * * *", "UTC", utc_ms(2026, 1, 15, 9, 0)),
            Ok(utc_ms(2026, 1, 16, 9, 0))
        );
        // Inclusive previous occurrence.
        assert_eq!(
            previous_occurrence_ms("0 9 * * *", "UTC", utc_ms(2026, 1, 15, 9, 0)),
            Ok(utc_ms(2026, 1, 15, 9, 0))
        );
        assert_eq!(
            previous_occurrence_ms("0 9 * * *", "UTC", utc_ms(2026, 1, 15, 8, 59)),
            Ok(utc_ms(2026, 1, 14, 9, 0))
        );
    }

    #[test]
    fn evaluates_in_the_configured_timezone() {
        let base = utc_ms(2026, 1, 15, 0, 0);
        // 09:00 in New York (EST, UTC-5) is 14:00 UTC.
        assert_eq!(
            next_occurrence_ms("0 9 * * *", "America/New_York", base),
            Ok(utc_ms(2026, 1, 15, 14, 0))
        );
        // Summer (EDT, UTC-4) moves it to 13:00 UTC.
        assert_eq!(
            next_occurrence_ms("0 9 * * *", "America/New_York", utc_ms(2026, 7, 1, 0, 0)),
            Ok(utc_ms(2026, 7, 1, 13, 0))
        );
        // Known names survive; garbage falls back to UTC.
        assert_eq!(normalize_timezone("Asia/Shanghai"), "Asia/Shanghai");
        assert_eq!(normalize_timezone("Mars/Olympus"), "UTC");
    }

    #[test]
    fn classifies_presets_and_custom_patterns() {
        assert_eq!(
            classify_cron("0 9 * * *"),
            Ok(SchedulePreset::Daily { hour: 9, minute: 0 })
        );
        assert_eq!(
            classify_cron("30 * * * *"),
            Ok(SchedulePreset::Hourly { minute: 30 })
        );
        assert_eq!(
            classify_cron("15 18 * * 1-5"),
            Ok(SchedulePreset::Weekdays {
                hour: 18,
                minute: 15
            })
        );
        assert_eq!(
            classify_cron("0 8 * * 1"),
            Ok(SchedulePreset::Weekly {
                weekday: 1,
                hour: 8,
                minute: 0
            })
        );
        assert_eq!(classify_cron("*/10 * * * *"), Ok(SchedulePreset::Custom));
        assert_eq!(classify_cron("0 9 1 * *"), Ok(SchedulePreset::Custom));
        assert_eq!(
            SchedulePreset::Weekdays {
                hour: 9,
                minute: 5
            }
            .to_cron(),
            Some("5 9 * * 1-5".to_owned())
        );
    }
}
