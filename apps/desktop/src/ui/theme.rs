//! Peno brand theme tokens, shared by the desktop shell.
//!
//! Built-in shadcn-style roles (`background`, `primary`, `secondary`,
//! `sidebar`, `success`, `warning`, ...) are overridden through NSH's token
//! registry so every `theme()` read and Tailwind token class picks them up.
//! Sidebar-specific roles use `rail-*` custom tokens (`theme().color("rail-muted")`)
//! so components inside the charcoal rail never borrow page-surface tokens.

use nsh_base::theme;
use nsh_core::element::{AdaptiveColor, Tokens};
use nsh_core::prelude::*;

/// The brand palette, shared with the TSX screens (`nsh.json` `"theme"`).
const BRAND_THEME: &str = include_str!("../../../peno-ui/theme.json");

/// `Registry::tokens_from` entry point: the app's theme file, else the brand one.
pub fn tokens_source(json: Option<&str>) -> Result<(Tokens, Vec<String>), String> {
    let tokens =
        nsh_base::tokens_of(Some(json.unwrap_or(BRAND_THEME))).map_err(|e| e.to_string())?;
    Ok((tokens, Vec::new()))
}

/// Standalone brand `Tokens` for the test fallback.
pub fn brand_tokens() -> Tokens {
    nsh_base::tokens_of(Some(BRAND_THEME)).unwrap_or_default()
}

/// Ensures the brand tokens are active in environments whose `ui_sets` list is
/// empty (e.g. bare `Headless::start(EngineConfig::new(...))` runs).
pub fn ensure_installed() {
    if theme().color("rail-surface").is_none() {
        set_tokens(brand_tokens());
    }
}

const CHARCOAL: AdaptiveColor = AdaptiveColor::rgb(0x312F2C, 0x312F2C);
const IVORY: AdaptiveColor = AdaptiveColor::rgb(0xFFF9EF, 0xFFF9EF);
const ORANGE: AdaptiveColor = AdaptiveColor::rgb(0xFF8001, 0xFF8001);

/// Semantic custom token lookup (`theme().color(name)` with fallback).
pub(crate) fn token_color(name: &str, fallback: AdaptiveColor) -> AdaptiveColor {
    theme().color(name).unwrap_or(fallback)
}

/// Primary surface of the main charcoal navigation rail.
pub(crate) fn rail_bg() -> AdaptiveColor {
    token_color("rail-bg", CHARCOAL)
}

pub(crate) fn rail_foreground() -> AdaptiveColor {
    token_color("rail-foreground", IVORY)
}

/// Open ring and orange signal dot from the Peno mark, as an SVG data URI.
pub(crate) fn signal_icon() -> &'static str {
    "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none'%3E%3Cpath d='M14.5 3.65A8.6 8.6 0 1 0 20.4 11' stroke='currentColor' stroke-linecap='round' stroke-width='2.3'/%3E%3Ccircle cx='18.6' cy='6.24' r='2.4' fill='%23FF8001'/%3E%3C/svg%3E"
}

/// Pure logo orange for non-text accents (dots, rings, progress tracks).
pub(crate) fn brand_accent() -> AdaptiveColor {
    token_color("brand-accent", ORANGE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brand_tokens_define_rail_and_semantic_roles() {
        let tokens = brand_tokens();
        assert!(tokens.color("rail-surface").is_some());
        assert!(tokens.color("rail-muted").is_some());
        assert!(tokens.color("success-bg").is_some());
        assert!(tokens.color("warning-bg").is_some());
        assert_eq!(tokens.number("radius"), Some(10.0));

        let (from_source, ignored) = tokens_source(None).expect("brand theme parses");
        assert!(ignored.is_empty(), "unexpected ignored values: {ignored:?}");
        assert_eq!(
            tokens.color("rail-surface"),
            from_source.color("rail-surface")
        );

        // Built-in `Theme` fields read kebab-case keys (`sidebar-foreground`, etc.);
        // underscores would silently fall back to shadcn's near-black defaults.
        let mut theme = nsh_base::Theme::default();
        theme.set_color("sidebar", tokens.color("sidebar").unwrap());
        theme.set_color(
            "sidebar-foreground",
            tokens.color("sidebar-foreground").unwrap(),
        );
        theme.set_color(
            "primary-foreground",
            tokens.color("primary-foreground").unwrap(),
        );
        theme.set_color("primary", tokens.color("primary").unwrap());
        theme.set_color(
            "secondary-foreground",
            tokens.color("secondary-foreground").unwrap(),
        );
        theme.set_color(
            "muted-foreground",
            tokens.color("muted-foreground").unwrap(),
        );
        assert_eq!(theme.sidebar, AdaptiveColor::rgb(0xF6F4EE, 0x292825));
        assert_eq!(
            theme.primary_foreground,
            AdaptiveColor::rgb(0xFFF9EF, 0x312F2C)
        );
        assert_eq!(theme.primary, AdaptiveColor::rgb(0x312F2C, 0xFFF9EF));
        assert_eq!(theme.sidebar_foreground, theme.primary);
        assert_eq!(theme.secondary_foreground, theme.primary);
        assert_eq!(
            theme.muted_foreground,
            AdaptiveColor::rgb(0x68645D, 0xC3BDB3)
        );
        assert_eq!(tokens.color("rail-bg"), Some(CHARCOAL));
        assert_eq!(tokens.color("rail-foreground"), Some(IVORY));
        assert_eq!(
            tokens.color("sidebar-accent"),
            Some(AdaptiveColor::rgb(0xFFE3BF, 0x57391E))
        );
        assert_ne!(theme.sidebar_foreground.light, theme.sidebar.light);
    }

    fn luma(channel: u32) -> f64 {
        let c = channel as f64 / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    fn contrast(fg: u32, bg: u32) -> f64 {
        let relative = |packed: u32| {
            0.2126 * luma((packed >> 24) & 0xff)
                + 0.7152 * luma((packed >> 16) & 0xff)
                + 0.0722 * luma((packed >> 8) & 0xff)
        };
        let (a, b) = (relative(fg), relative(bg));
        let (hi, lo) = if a > b { (a, b) } else { (b, a) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn code_surface_and_terminal_tokens_meet_45_contrast_in_both_modes() {
        let tokens = brand_tokens();
        let pair = |fg: &str, bg: &str| (tokens.color(fg).unwrap(), tokens.color(bg).unwrap());
        let (code_fg, code_bg) = pair("code-foreground", "code-bg");
        let (foreground, code_surface) = pair("foreground", "code-surface");
        let (muted_fg, muted) = pair("muted-foreground", "muted");
        let packed = |color: AdaptiveColor, dark: bool| {
            (if dark { color.dark } else { color.light })
                .to_rgb()
                .to_packed()
                .0
        };
        for dark in [false, true] {
            let (code_fg, code_bg) = (packed(code_fg, dark), packed(code_bg, dark));
            let (foreground, code_surface) = (packed(foreground, dark), packed(code_surface, dark));
            let (muted_fg, muted) = (packed(muted_fg, dark), packed(muted, dark));
            assert!(
                contrast(code_fg, code_bg) >= 4.5,
                "code-foreground={code_fg:08x} on code-bg={code_bg:08x} (dark={dark})"
            );
            assert!(
                contrast(foreground, code_surface) >= 4.5,
                "foreground={foreground:08x} on code-surface={code_surface:08x} (dark={dark})"
            );
            assert!(
                contrast(muted_fg, muted) >= 4.5,
                "muted-foreground={muted_fg:08x} on muted={muted:08x} (dark={dark}) ratio={:.2}",
                contrast(muted_fg, muted)
            );
            // `code-foreground` is paired with `code-bg`, never with `muted`;
            // see the desktop message-rendering contrast audit.
        }
    }

    #[test]
    fn signal_icon_is_a_valid_svg_data_uri() {
        let uri = signal_icon();
        assert!(uri.starts_with("data:image/svg+xml,"));
        assert!(uri.contains("M14.5 3.65A8.6"));
        assert!(uri.contains("fill='%23FF8001'"));
        assert!(!uri.starts_with("<svg"));
    }
}
