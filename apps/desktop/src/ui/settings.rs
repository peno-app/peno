//! The Agents tab's default configuration picker, the one settings control not
//! yet ported to TSX.

mod default_config;

use nsh_core::prelude::*;

/// The Agents tab's default configuration picker (not yet ported to TSX).
#[component]
pub fn DefaultConfigPicker() -> impl IntoElement {
    default_config::default_config_picker(crate::bridge::store())
}
