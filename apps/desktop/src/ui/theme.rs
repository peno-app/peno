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

const CHARCOAL: AdaptiveColor = AdaptiveColor::rgb(0x312F2C, 0x312F2C);
const IVORY: AdaptiveColor = AdaptiveColor::rgb(0xFFF9EF, 0xFFF9EF);
const FOG: AdaptiveColor = AdaptiveColor::rgb(0xC9C3B9, 0xC9C3B9);
const ORANGE: AdaptiveColor = AdaptiveColor::rgb(0xFF8001, 0xFF8001);
pub(crate) const WHITE: AdaptiveColor = AdaptiveColor::rgb(0xFFFFFF, 0xFFFFFF);
pub(crate) const SCRIM: AdaptiveColor = AdaptiveColor::rgb(0x11100F, 0x11100F);

fn apply_brand(t: &mut Tokens) {
    let ink = AdaptiveColor::rgb(0x312F2C, 0xFFF9EF);
    let side = AdaptiveColor::rgb(0xF6F4EE, 0x292825);
    let surface = AdaptiveColor::rgb(0xFFFFFF, 0x302E2B);
    let tint = AdaptiveColor::rgb(0xFFEBD2, 0x4A3523);
    let selection = AdaptiveColor::rgb(0xFFE3BF, 0x57391E);
    let divider = AdaptiveColor::rgb(0xE4E1D9, 0x48453F);
    let focus = AdaptiveColor::rgb(0xAD5509, 0xFF9F44);
    let danger = AdaptiveColor::rgb(0xAD3733, 0xFFADA5);
    for (name, value) in [
        ("background", AdaptiveColor::rgb(0xFFFEFC, 0x232220)),
        ("foreground", ink),
        ("card", surface),
        ("card-foreground", ink),
        ("popover", surface),
        ("popover-foreground", ink),
        ("primary", ink),
        ("primary-foreground", AdaptiveColor::rgb(0xFFF9EF, 0x312F2C)),
        ("secondary", tint),
        ("secondary-foreground", ink),
        ("muted", AdaptiveColor::rgb(0xEFEDE7, 0x403D38)),
        ("muted-foreground", AdaptiveColor::rgb(0x68645D, 0xC3BDB3)),
        ("accent", tint),
        ("accent-foreground", ink),
        ("destructive", danger),
        ("border", divider),
        ("input", AdaptiveColor::rgb(0xD5D1C7, 0x615B53)),
        ("ring", focus),
        ("sidebar", side),
        ("sidebar-foreground", ink),
        ("sidebar-primary", ORANGE),
        ("sidebar-primary-foreground", CHARCOAL),
        ("sidebar-accent", selection),
        ("sidebar-accent-foreground", ink),
        ("sidebar-border", divider),
        ("sidebar-ring", focus),
        ("success", AdaptiveColor::rgb(0x276949, 0x95DAB5)),
        ("success-bg", AdaptiveColor::rgb(0xE3F3E9, 0x233D32)),
        ("warning", AdaptiveColor::rgb(0x905000, 0xF2C14E)),
        ("warning-bg", tint),
        ("accent-ink", AdaptiveColor::rgb(0x8C4306, 0xFFB369)),
        ("accent-line", focus),
        ("surface-subtle", AdaptiveColor::rgb(0xF9F8F4, 0x2C2A27)),
        ("code-bg", CHARCOAL),
        ("code-foreground", IVORY),
        ("danger-bg", AdaptiveColor::rgb(0xFCEBE8, 0x4E2D2B)),
        ("danger-ink", danger),
        ("brand-accent", ORANGE),
        ("nav-selected-bg", selection),
        ("settings-nav-bg", side),
        ("rail-bg", CHARCOAL),
        ("rail-foreground", IVORY),
        ("rail-muted", FOG),
        ("rail-surface", AdaptiveColor::rgb(0x47443F, 0x47443F)),
        ("switch-off", AdaptiveColor::rgb(0xA8A49D, 0x6A655C)),
    ] {
        t.set_color(name, value);
    }
    t.set_number("radius", 10.0);
}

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

pub(crate) fn rail_muted() -> AdaptiveColor {
    token_color("rail-muted", FOG)
}

pub(crate) fn surface_subtle() -> AdaptiveColor {
    token_color("surface-subtle", theme().muted)
}

pub(crate) fn code_bg() -> AdaptiveColor {
    token_color("code-bg", CHARCOAL)
}

pub(crate) fn code_foreground() -> AdaptiveColor {
    token_color("code-foreground", IVORY)
}

/// Open ring and orange signal dot from the Peno mark.
pub(crate) fn signal_icon() -> &'static str {
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path d="M14.5 3.65A8.6 8.6 0 1 0 20.4 11" stroke="currentColor" stroke-linecap="round" stroke-width="2.3"/><circle cx="18.6" cy="6.24" r="2.4" fill="#FF8001"/></svg>"##
}

/// Readable secondary text color on light/dark page surfaces.
pub(crate) fn accent_ink() -> AdaptiveColor {
    token_color("accent-ink", theme().primary)
}

pub(crate) fn success_color() -> AdaptiveColor {
    token_color("success", theme().primary)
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
    token_color("brand-accent", ORANGE)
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
}
