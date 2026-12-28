//! App-styled switch control.

use nsh_base::theme;
use nsh_base::{SwitchElement, switch};
use nsh_core::prelude::*;

pub(crate) fn switch_control(
    test_id: &str,
    checked: impl Fn() -> bool + 'static,
    on_change: impl Fn(&bool) + 'static,
    accessibility_label: impl Fn() -> Option<SharedString> + 'static,
) -> SwitchElement {
    switch()
        .test_id(test_id)
        .checked(checked)
        .on_change(on_change)
        .accessibility_label(accessibility_label)
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .hover(|s| s.opacity(0.9))
        .active(|s| s.opacity(0.75))
        .transition_opacity()
        .duration(super::feedback_ms)
        .track_style(|s| {
            s.w(px(super::SWITCH_WIDTH))
                .h(px(20.0))
                .rounded_full()
                .p(px(2.0))
                .flex_row()
                .items_center()
                .bg(move || crate::ui::theme::token_color("switch-off", theme().input))
                .transition_colors()
                .duration(super::feedback_ms)
                .checked(|s| s.bg(crate::ui::theme::brand_accent))
        })
        .thumb_style(|s| {
            s.w(px(16.0))
                .h(px(16.0))
                .rounded_full()
                .bg(crate::ui::theme::WHITE)
                .translate_x(px(0.0))
                .transition()
                .duration(super::feedback_ms)
                .checked(|s| s.bg(crate::ui::theme::rail_bg).translate_x(px(14.0)))
        })
}
