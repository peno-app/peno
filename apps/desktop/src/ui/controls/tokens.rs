//! Shared control metrics and interaction tokens.

pub(crate) fn feedback_ms() -> f32 {
    if nsh_core::prelude::reduce_motion() {
        0.0
    } else {
        120.0
    }
}

pub(crate) const RADIUS_SM: f32 = 8.0;
pub(crate) const RADIUS_LG: f32 = 10.0;

pub(crate) const BUTTON_ACTIVE_OPACITY: f32 = 0.7;
pub(crate) const BUTTON_HOVER_OPACITY: f32 = 0.88;
pub(crate) const BUTTON_DISABLED_OPACITY: f32 = 0.5;

pub(crate) const SURFACE_HOVER_ALPHA: f32 = 0.06;
pub(crate) const SURFACE_HOVER_ALPHA_STRONG: f32 = 0.10;

pub(crate) const ICON_ACTIVE_OPACITY: f32 = 0.65;
pub(crate) const ICON_DISABLED_OPACITY: f32 = 0.38;
pub(crate) const ICON_HOVER_ALPHA: f32 = 0.08;
