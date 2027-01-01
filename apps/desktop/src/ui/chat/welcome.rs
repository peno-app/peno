//! Workspace welcome, folder drop artwork and the empty-session prompt.

use crate::ui::theme as ui_theme;
use nsh_base::theme;
use nsh_core::element::color;

/// The folder illustration shares the app's adaptive palette. The orbit and paper
/// are SVG artwork, not a screenshot, so they stay sharp at any display scale.
pub(crate) fn folder_artwork() -> String {
    use std::fmt::Write;
    let outline = color(theme().input).to_hex();
    let background = color(theme().background).to_hex();
    let orange = color(ui_theme::brand_accent()).to_hex();
    let ink = color(theme().foreground).to_hex();
    let coal = color(ui_theme::rail_bg()).to_hex();
    let paper = color(ui_theme::rail_foreground()).to_hex();
    let mut dots = String::new();
    for i in -6..=6 {
        for j in -3..=3 {
            if i * i + 3 * j * j < 42 {
                let _ = write!(
                    dots,
                    r#"<circle cx="{}" cy="{}" r="1.15"/>"#,
                    i * 20,
                    j * 20
                );
            }
        }
    }
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 144" width="256" height="144">
<g transform="translate(128 72)" stroke-linecap="round" stroke-linejoin="round">
<g fill="{outline}">{dots}</g>
<path d="M-66 38C-113 32-101-30-38-45S79-45 84-16" stroke="{outline}" fill="none" stroke-width="1.4" stroke-dasharray="3 5"/>
<circle cx="-85" cy="-22" r="5" fill="{orange}" stroke="{background}" stroke-width="1.5"/>
<path d="M-57 26v-51q0-9 9-9h28l11 12h57q9 0 9 9v39Z" stroke="{ink}" stroke-width="2" fill="{coal}"/>
<g transform="rotate(-9)"><rect x="-34" y="-41" width="71" height="71" rx="6" fill="{paper}" stroke="{outline}"/>
<path d="M-5-26l-5 5 5 5M5-26l5 5-5 5M2-29l-4 16" stroke="{coal}" fill="none" stroke-width="1.8"/></g>
<path d="M-56 34l-6-36q-1-7 6-7H56q7 0 6 7l-6 36q-1 8-10 8h-92q-9 0-10-8Z" stroke="{orange}" stroke-width="1.5" fill="{orange}"/>
<path d="M0 9v14M-7 16H7" stroke="{coal}" stroke-width="2.5"/>
<circle cx="77" cy="-37" r="9" fill="{orange}" stroke="{background}" stroke-width="3"/>
</g></svg>"#
    )
}
