//! Shared interactive controls and option rows.
//!
//! Pages keep their own layout, but selects, switches, segmented controls,
//! buttons and option rows come from here so density variants stay coherent.

use nsh_core::element::{ImageSrc, svg};
use nsh_core::prelude::*;

mod button;
mod row;
mod tokens;

pub(crate) use button::{Button, ButtonTone, ControlSize, IconButton, IconButtonTone};
pub(crate) use row::RowButton;

pub(crate) const EDIT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 20h9"/><path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z"/></svg>"#;
pub(crate) const REMOVE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"#;

pub(crate) fn control_icon(markup: &'static str, size: f32) -> impl IntoElement {
    svg(ImageSrc::svg_markup(markup))
        .flex_none()
        .w(px(size))
        .h(px(size))
}
