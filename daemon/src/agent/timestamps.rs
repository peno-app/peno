//! Parse wall-clock timestamps recorded alongside provider transcript events.

use chrono::{DateTime, NaiveDateTime};
use serde_json::Value;

const TIMESTAMP_KEYS: &[&str] = &["timestamp", "created_at", "createdAt", "time"];
const NESTED_SOURCES: &[&str] = &["message", "payload"];

/// Milliseconds since the Unix epoch recorded by a transcript record, if any.
pub fn record_timestamp_ms(record: &Value) -> Option<u64> {
    find_timestamp(record)
        .or_else(|| {
            NESTED_SOURCES
                .iter()
                .find_map(|key| record.get(*key).and_then(find_timestamp))
        })
}

fn find_timestamp(value: &Value) -> Option<u64> {
    TIMESTAMP_KEYS
        .iter()
        .find_map(|key| value.get(*key).and_then(timestamp_value_ms))
}

fn timestamp_value_ms(value: &Value) -> Option<u64> {
    match value {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|value| value.round() as i64))
            .and_then(normalize_epoch),
        Value::String(text) => parse_timestamp_text(text),
        _ => None,
    }
}

fn parse_timestamp_text(text: &str) -> Option<u64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(datetime) = DateTime::parse_from_rfc3339(text) {
        return positive_millis(datetime.timestamp_millis());
    }
    if let Ok(epoch) = text.parse::<i64>() {
        return normalize_epoch(epoch);
    }
    for format in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f"] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(text, format) {
            return positive_millis(naive.and_utc().timestamp_millis());
        }
    }
    None
}

fn positive_millis(raw: i64) -> Option<u64> {
    (raw > 0).then_some(raw as u64)
}

fn normalize_epoch(raw: i64) -> Option<u64> {
    if raw <= 0 {
        return None;
    }
    let millis = if raw >= 100_000_000_000 {
        raw
    } else if raw >= 1_000_000_000 {
        raw.saturating_mul(1000)
    } else {
        return None;
    };
    Some(millis as u64)
}

/// Convert a timestamp text (ISO 8601 or epoch) to Unix milliseconds.
pub fn parse_timestamp_ms(value: &Value) -> Option<u64> {
    timestamp_value_ms(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_iso_and_epoch_timestamps() {
        assert_eq!(
            record_timestamp_ms(&json!({"timestamp": "2026-12-20T14:05:12.560Z"})),
            Some(1797775512560)
        );
        assert_eq!(
            record_timestamp_ms(&json!({"timestamp": 1733234401000_i64})),
            Some(1733234401000)
        );
        assert_eq!(
            record_timestamp_ms(&json!({"message": {"timestamp": 1733234402_i64}})),
            Some(1733234402000)
        );
        assert_eq!(
            record_timestamp_ms(&json!({"timestamp": "2026-12-20T22:05:12+08:00"})),
            Some(1797775512000)
        );
    }

    #[test]
    fn ignores_missing_or_implausible_values_and_prefers_top_level() {
        assert_eq!(record_timestamp_ms(&json!({})), None);
        assert_eq!(record_timestamp_ms(&json!({"timestamp": 0})), None);
        assert_eq!(record_timestamp_ms(&json!({"timestamp": 42})), None);
        assert_eq!(
            record_timestamp_ms(&json!({
                "timestamp": "2026-12-20T14:05:12Z",
                "message": {"timestamp": 1733234401000_i64}
            })),
            Some(1797775512000)
        );
    }
}
