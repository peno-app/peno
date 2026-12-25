//! Compact and exact number formatting shared by status text and tooltips.

/// Compact token count for status text and tooltips (`1.2K`, `3.4M`).
pub(crate) fn format_tokens(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        format!("{:.1}M", tokens as f64 / 1_000_000.0)
    } else if tokens >= 1_000 {
        format!("{:.1}K", tokens as f64 / 1_000.0)
    } else {
        tokens.to_string()
    }
}

/// Generation speed in output tokens per second.
pub(crate) fn format_speed(tps: f64) -> String {
    if tps >= 100.0 {
        format!("{tps:.0} tok/s")
    } else {
        format!("{tps:.1} tok/s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_compact_token_counts() {
        assert_eq!(format_tokens(0), "0");
        assert_eq!(format_tokens(999), "999");
        assert_eq!(format_tokens(1_000), "1.0K");
        assert_eq!(format_tokens(12_500), "12.5K");
        assert_eq!(format_tokens(200_000), "200.0K");
        assert_eq!(format_tokens(1_000_000), "1.0M");
        assert_eq!(format_tokens(1_183_329), "1.2M");
    }

    #[test]
    fn formats_generation_speed() {
        assert_eq!(format_speed(45.24), "45.2 tok/s");
        assert_eq!(format_speed(100.0), "100 tok/s");
        assert_eq!(format_speed(2_000.0), "2000 tok/s");
    }
}
