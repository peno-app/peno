//! How long ago a session was active.

use crate::i18n::tr;

pub(crate) fn format_relative_time(timestamp_ms: u64) -> String {
    if timestamp_ms == 0 {
        return String::new();
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0);
    let chinese = crate::i18n::chinese();
    if now <= timestamp_ms {
        return tr("now", "刚刚").to_string();
    }
    let seconds = (now - timestamp_ms) / 1000;
    if seconds < 60 {
        tr("now", "刚刚").to_string()
    } else if seconds < 3600 {
        let minutes = seconds / 60;
        if chinese {
            format!("{minutes} 分钟")
        } else {
            format!("{minutes}m")
        }
    } else if seconds < 86_400 {
        let hours = seconds / 3600;
        if chinese {
            format!("{hours} 小时")
        } else {
            format!("{hours}h")
        }
    } else if seconds < 2 * 86_400 {
        tr("Yesterday", "昨天").to_string()
    } else {
        let days = seconds / 86_400;
        if chinese {
            format!("{days} 天")
        } else {
            format!("{days}d")
        }
    }
}
