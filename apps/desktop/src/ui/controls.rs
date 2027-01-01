//! Shared interactive controls and option rows.
//!
//! Pages keep their own layout, but selects, switches, segmented controls,
//! buttons and option rows come from here so density variants stay coherent.

use nsh_core::element::{ImageSrc, svg};
use nsh_core::prelude::*;

mod button;
mod row;
mod tokens;

pub(crate) use button::{Button, ControlSize, IconButton, IconButtonTone};
pub(crate) use row::RowButton;

pub(crate) fn control_icon(markup: &'static str, size: f32) -> impl IntoElement {
    svg(ImageSrc::svg_markup(markup))
        .flex_none()
        .w(px(size))
        .h(px(size))
}
