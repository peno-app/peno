//! Shared control metrics and interaction tokens.

pub(crate) const FIELD_HEIGHT: f32 = 38.0;
pub(crate) const SWITCH_WIDTH: f32 = 34.0;
pub(crate) const FIELD_RADIUS: f32 = 9.0;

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

pub(crate) const SIDEBAR_HOVER_ALPHA: f32 = 0.06;

pub(crate) const ICON_ACTIVE_OPACITY: f32 = 0.65;
pub(crate) const ICON_DISABLED_OPACITY: f32 = 0.38;
pub(crate) const ICON_HOVER_ALPHA: f32 = 0.08;

pub(crate) const QUIET_TRIGGER_HEIGHT: f32 = 32.0;
pub(crate) const QUIET_TRIGGER_RADIUS: f32 = 9.0;
pub(crate) const QUIET_TRIGGER_PADDING_X: f32 = 10.0;
pub(crate) const QUIET_TRIGGER_FONT_SIZE: f32 = 13.0;
pub(crate) const QUIET_TRIGGER_BORDER_OPACITY: f32 = 0.45;
pub(crate) const QUIET_TRIGGER_HOVER_BG_OPACITY: f32 = 0.05;
pub(crate) const QUIET_TRIGGER_ACTIVE_OPACITY: f32 = 0.7;
