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

/// `Registry::tokens_from` entry point: base shadcn tokens plus Peno's brand roles.
pub fn tokens_source(json: Option<&str>) -> Result<(Tokens, Vec<String>), String> {
    let mut tokens = nsh_base::tokens_of(json).map_err(|e| e.to_string())?;
    apply_brand(&mut tokens);
    Ok((tokens, Vec::new()))
}

/// Standalone `Tokens` for `Root::tokens(...)` and the test fallback.
pub fn brand_tokens() -> Tokens {
    let mut tokens = nsh_base::tokens_of(None).unwrap_or_default();
    apply_brand(&mut tokens);
    tokens
}

/// Ensures the brand tokens are active in environments whose `ui_sets` list is
/// empty (e.g. bare `Headless::start(EngineConfig::new(...))` runs).
pub fn ensure_installed() {
    if theme().color("rail-surface").is_none() {
        set_tokens(brand_tokens());
    }
}

fn apply_brand(t: &mut Tokens) {
    t.set_color("background", AdaptiveColor::rgb(0xFAF9F6, 0x2A2826));
    t.set_color("foreground", AdaptiveColor::rgb(0x2D2A27, 0xFFF9EF));
    t.set_color("card", AdaptiveColor::rgb(0xFFFFFF, 0x34312E));
    t.set_color("card-foreground", AdaptiveColor::rgb(0x2D2A27, 0xFFF9EF));
    t.set_color("popover", AdaptiveColor::rgb(0xFFFFFF, 0x34312E));
    t.set_color("popover-foreground", AdaptiveColor::rgb(0x2D2A27, 0xFFF9EF));
    // Logo primary action: charcoal fill + ivory text in light appearance,
    // ivory fill + charcoal text in dark appearance. Pure brand orange is
    // reserved for small accents (`brand-accent`, e.g. dots, progress rings).
    t.set_color("primary", AdaptiveColor::rgb(0x312F2C, 0xFFF9EF));
    t.set_color("primary-foreground", AdaptiveColor::rgb(0xFFF9EF, 0x312F2C));
    // Soft brand-tinted surface for user bubbles and selected accents; text on
    // `secondary` uses `secondary_foreground` (warm dark ink in light mode).
    t.set_color("secondary", AdaptiveColor::rgb(0xFFEBD5, 0x513923));
    t.set_color(
        "secondary-foreground",
        AdaptiveColor::rgb(0x2D2A27, 0xFFF9EF),
    );
    t.set_color("muted", AdaptiveColor::rgb(0xF2F0EB, 0x403D39));
    t.set_color("muted-foreground", AdaptiveColor::rgb(0x6B645C, 0xC4BDB4));
    t.set_color("accent", AdaptiveColor::rgb(0xEFECE6, 0x403D39));
    t.set_color("accent-foreground", AdaptiveColor::rgb(0x2D2A27, 0xFFF9EF));
    t.set_color("destructive", AdaptiveColor::rgb(0xC0433A, 0xF08A80));
    t.set_color("border", AdaptiveColor::rgb(0xE6E2DB, 0x45413D));
    t.set_color("input", AdaptiveColor::rgb(0xD8D3CB, 0x5A554D));
    t.set_color("ring", AdaptiveColor::rgb(0xC56719, 0xFF9639));

    // Dialog navigation (Settings) uses the light/dark `sidebar` roles; the main
    // charcoal rail reads dedicated `rail-bg` / `rail-*` tokens so its dark surface
    // never borrows or imposes colors on modal sidebars.
    t.set_color("sidebar", AdaptiveColor::rgb(0xF3F1EC, 0x262422));
    t.set_color("sidebar-foreground", AdaptiveColor::rgb(0x2D2A27, 0xF2EDE5));
    t.set_color("sidebar-primary", AdaptiveColor::rgb(0xFF8101, 0xFF8101));
    t.set_color(
        "sidebar-primary-foreground",
        AdaptiveColor::rgb(0x25221F, 0x25221F),
    );
    t.set_color("sidebar-accent", AdaptiveColor::rgb(0xE8E4DC, 0x34312E));
    t.set_color(
        "sidebar-accent-foreground",
        AdaptiveColor::rgb(0x2D2A27, 0xFFF9EF),
    );
    t.set_color("sidebar-border", AdaptiveColor::rgb(0xE2DED6, 0x3D3935));
    t.set_color("sidebar-ring", AdaptiveColor::rgb(0xC56719, 0xFF9639));

    for (name, light, dark) in [
        ("success", 0x276647, 0x96DEB0),
        ("success-bg", 0xE6F3E9, 0x243E31),
        ("warning", 0x95510B, 0xF5B75D),
        ("warning-bg", 0xFFF0D7, 0x4A361D),
        ("accent-ink", 0x94470B, 0xFFAD66),
        ("accent-line", 0xC56719, 0xFF9639),
        ("surface-subtle", 0xF4F2ED, 0x3A3633),
        ("code-bg", 0x312F2C, 0x22211F),
        ("code-foreground", 0xF2EDE5, 0xE4DED5),
        ("danger-bg", 0xFDEAE6, 0x4A2B28),
        ("danger-ink", 0xAA3830, 0xFFA89F),
        // Rail tokens (dark charcoal in both themes).
        ("brand-accent", 0xFF8001, 0xFF8001),
        ("nav-selected-bg", 0xFFEBD5, 0x3D3227),
        ("settings-nav-bg", 0xF4F1EB, 0x23211E),
        ("rail-bg", 0x312F2C, 0x22211F),
        ("rail-foreground", 0xF2EDE5, 0xF2EDE5),
        ("rail-muted", 0xBDB7AF, 0xBEB7AE),
        ("rail-subtle", 0xA9A39B, 0xA9A39B),
        ("rail-surface", 0x413E39, 0x2E2C29),
        ("rail-surface-border", 0x544F49, 0x45413D),
        ("rail-selected", 0x574232, 0x4A382B),
        ("rail-selected-hover", 0x624B39, 0x523E30),
        ("rail-hover", 0x3B3834, 0x2D2B28),
        ("rail-divider", 0x544F49, 0x3A3733),
    ] {
        t.set_color(name, AdaptiveColor::rgb(light, dark));
    }
    t.set_number("radius", 10.0);
}

/// Semantic custom token lookup (`theme().color(name)` with fallback).
pub(crate) fn token_color(name: &str, fallback: AdaptiveColor) -> AdaptiveColor {
    theme().color(name).unwrap_or(fallback)
}

/// Primary surface of the main charcoal navigation rail.
pub(crate) fn rail_bg() -> AdaptiveColor {
    token_color("rail-bg", AdaptiveColor::rgb(0x312F2C, 0x22211F))
}

/// Primary foreground drawn on the charcoal rail.
pub(crate) fn rail_foreground() -> AdaptiveColor {
    token_color("rail-foreground", AdaptiveColor::rgb(0xF2EDE5, 0xF2EDE5))
}

/// Readable secondary text color for content drawn on the charcoal rail.
pub(crate) fn rail_muted() -> AdaptiveColor {
    token_color("rail-muted", AdaptiveColor::rgb(0xBDB7AF, 0xBEB7AE))
}

/// Readable secondary text color on light/dark page surfaces.
pub(crate) fn accent_ink() -> AdaptiveColor {
    token_color("accent-ink", theme().primary)
}

pub(crate) fn success_color() -> AdaptiveColor {
    token_color("success", theme().primary)
}

pub(crate) fn success_bg() -> AdaptiveColor {
    token_color("success-bg", theme().muted)
}

pub(crate) fn warning_color() -> AdaptiveColor {
    token_color("warning", theme().primary)
}

pub(crate) fn warning_bg() -> AdaptiveColor {
    token_color("warning-bg", theme().muted)
}

pub(crate) fn accent_line() -> AdaptiveColor {
    token_color("accent-line", theme().primary)
}

/// Pure logo orange for non-text accents (dots, rings, progress tracks).
pub(crate) fn brand_accent() -> AdaptiveColor {
    token_color("brand-accent", AdaptiveColor::rgb(0xFF8001, 0xFF8001))
}

pub(crate) fn nav_selected_bg() -> AdaptiveColor {
    token_color("nav-selected-bg", theme().secondary)
}

pub(crate) fn settings_nav_bg() -> AdaptiveColor {
    token_color("settings-nav-bg", theme().muted)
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
        assert_eq!(theme.sidebar, AdaptiveColor::rgb(0xF3F1EC, 0x262422));
        assert_eq!(
            theme.sidebar_foreground,
            AdaptiveColor::rgb(0x2D2A27, 0xF2EDE5)
        );
        assert_eq!(
            theme.primary_foreground,
            AdaptiveColor::rgb(0xFFF9EF, 0x312F2C)
        );
        assert_eq!(theme.primary, AdaptiveColor::rgb(0x312F2C, 0xFFF9EF));
        assert_eq!(
            theme.secondary_foreground,
            AdaptiveColor::rgb(0x2D2A27, 0xFFF9EF)
        );
        assert_eq!(
            theme.muted_foreground,
            AdaptiveColor::rgb(0x6B645C, 0xC4BDB4)
        );
        assert_eq!(
            tokens.color("rail-bg"),
            Some(AdaptiveColor::rgb(0x312F2C, 0x22211F))
        );
        assert_eq!(
            tokens.color("rail-foreground"),
            Some(AdaptiveColor::rgb(0xF2EDE5, 0xF2EDE5))
        );
        assert_ne!(theme.sidebar_foreground.light, theme.sidebar.light);
    }
}
