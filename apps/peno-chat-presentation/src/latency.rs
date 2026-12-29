//! Shared thresholds for the link latency shown on paired-device rows.

/// At or below this many milliseconds, latency is considered good.
pub const GOOD_LATENCY_MS: u32 = 80;
/// Above this many milliseconds, latency is considered poor.
pub const FAIR_LATENCY_MS: u32 = 200;
/// A displayed latency older than this is hidden until a new sample arrives.
pub const LATENCY_STALE_MS: i64 = 15_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LatencyQuality {
    Good,
    Fair,
    Poor,
}

/// Classify a phone-to-desktop application RTT in milliseconds.
pub fn latency_quality(rtt_ms: u32) -> LatencyQuality {
    if rtt_ms <= GOOD_LATENCY_MS {
        LatencyQuality::Good
    } else if rtt_ms <= FAIR_LATENCY_MS {
        LatencyQuality::Fair
    } else {
        LatencyQuality::Poor
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thresholds_match_the_shared_ui_contract() {
        assert_eq!(latency_quality(0), LatencyQuality::Good);
        assert_eq!(latency_quality(10), LatencyQuality::Good);
        assert_eq!(latency_quality(80), LatencyQuality::Good);
        assert_eq!(latency_quality(81), LatencyQuality::Fair);
        assert_eq!(latency_quality(200), LatencyQuality::Fair);
        assert_eq!(latency_quality(201), LatencyQuality::Poor);
        assert_eq!(latency_quality(60_000), LatencyQuality::Poor);
    }
}
