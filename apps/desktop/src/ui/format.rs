//! Compact and exact number formatting shared by status text and tooltips.

const TOKEN_UNITS: [(u128, &str); 3] = [(1_000, "K"), (1_000_000, "M"), (1_000_000_000, "B")];

/// Compact token count for status text and tooltips (`1.2K`, `3.4M`).
///
/// Picks the unit from the printed value so rounding never produces `1000K`,
/// and trims whole fractions (`200K` rather than `200.0K`).
pub(crate) fn format_tokens(tokens: u64) -> String {
    if tokens < 1_000 {
        return tokens.to_string();
    }
    let count = u128::from(tokens);
    for (divisor, suffix) in TOKEN_UNITS {
        let tenths = (count * 10 + divisor / 2) / divisor;
        if tenths < 10_000 {
            return format_scaled_tenths(tenths, suffix);
        }
    }
    let (divisor, suffix) = TOKEN_UNITS[TOKEN_UNITS.len() - 1];
    format_scaled_tenths((count * 10 + divisor / 2) / divisor, suffix)
}

fn format_scaled_tenths(tenths: u128, suffix: &str) -> String {
    let whole = tenths / 10;
    let fraction = tenths % 10;
    if fraction == 0 {
        format!("{whole}{suffix}")
    } else {
        format!("{whole}.{fraction}{suffix}")
    }
}

/// Exact token count with thousands separators for tooltips (`1,183,329`).
pub(crate) fn format_tokens_exact(tokens: u64) -> String {
    let digits = tokens.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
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
        assert_eq!(format_tokens(1_000), "1K");
        assert_eq!(format_tokens(12_000), "12K");
        assert_eq!(format_tokens(12_500), "12.5K");
        assert_eq!(format_tokens(200_000), "200K");
        assert_eq!(format_tokens(999_940), "999.9K");
        assert_eq!(format_tokens(999_950), "1M");
        assert_eq!(format_tokens(999_999), "1M");
        assert_eq!(format_tokens(1_000_000), "1M");
        assert_eq!(format_tokens(1_183_329), "1.2M");
        assert_eq!(format_tokens(999_940_000), "999.9M");
        assert_eq!(format_tokens(999_950_000), "1B");
        assert_eq!(format_tokens(1_000_000_000), "1B");
        assert_eq!(format_tokens(1_500_000_000), "1.5B");
    }

    #[test]
    fn formats_generation_speed() {
        assert_eq!(format_speed(45.24), "45.2 tok/s");
        assert_eq!(format_speed(100.0), "100 tok/s");
        assert_eq!(format_speed(2_000.0), "2000 tok/s");
    }

    #[test]
    fn formats_exact_token_counts_with_thousands_separators() {
        assert_eq!(format_tokens_exact(0), "0");
        assert_eq!(format_tokens_exact(999), "999");
        assert_eq!(format_tokens_exact(1_000), "1,000");
        assert_eq!(format_tokens_exact(12_345), "12,345");
        assert_eq!(format_tokens_exact(1_183_329), "1,183,329");
        assert_eq!(format_tokens_exact(1_000_000_000), "1,000,000,000");
        assert_eq!(format_tokens_exact(u64::MAX), "18,446,744,073,709,551,615");
    }
}
