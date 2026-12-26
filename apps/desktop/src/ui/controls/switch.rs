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
        .cursor_pointer()
        .active(|s| s.opacity(0.75))
        .transition_opacity()
        .track_style(|s| {
            s.w(px(40.0))
                .h(px(22.0))
                .rounded(px(11.0))
                .p(px(2.0))
                .flex_row()
                .items_center()
                .bg(move || theme().muted)
                .transition_colors()
                .checked(|s| s.bg(move || crate::ui::theme::brand_accent()))
        })
        .thumb_style(|s| {
            s.w(px(18.0))
                .h(px(18.0))
                .rounded(px(9.0))
                .bg(AdaptiveColor::rgb(0xffffff, 0xffffff))
                .translate_x(px(0.0))
                .transition()
                .checked(|s| {
                    s.bg(AdaptiveColor::rgb(0xffffff, 0xffffff))
                        .translate_x(px(18.0))
                })
        })
}
