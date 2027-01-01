//! Shared shell for management panes, including the native title-bar inset.

use nsh_base::{ButtonElement, button, theme};
use nsh_core::prelude::*;

use super::controls::control_icon;
use super::controls::{BUTTON_ACTIVE_OPACITY, BUTTON_DISABLED_OPACITY, feedback_ms};

pub(super) fn header(icon: &'static str, title: impl Fn() -> String + 'static) -> View {
    view()
        .w_full()
        .min_h(px(66.0))
        .flex_none()
        .pl_6()
        .pr(move || px(20.0) + nsh_core::element::desktop::title_bar().right)
        .flex_row()
        .items_center()
        .gap_3()
        .border_b_1()
        .border_b_color(move || theme().border)
        .window_drag(true)
        .child(control_icon(icon, 20.0))
        .child(
            text(title)
                .role(AccessibilityRole::Header)
                .accessibility_level(1)
                .min_w(px(0.0))
                .flex_1()
                .text_base()
                .font_weight(FontWeight::MEDIUM)
                .truncate(),
        )
}

// Toolbar actions have a leading icon and can collapse to that icon without
// changing the accessible label or replacing the control that has focus.
pub(super) fn action(
    id: &str,
    icon: impl IntoElement,
    label: impl Fn() -> String + Copy + 'static,
    compact: impl Fn() -> bool + 'static,
) -> ButtonElement {
    button()
        .test_id(id)
        .accessibility_label(move || Some(label().into()))
        .min_h(px(34.0))
        .px_3()
        .flex_row()
        .items_center()
        .justify_center()
        .gap_2()
        .rounded(px(crate::ui::controls::FIELD_RADIUS))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().input)
        .bg(move || theme().card)
        .text_color(move || theme().foreground)
        .hover(|s| s.bg(move || theme().muted))
        .active(|s| s.opacity(BUTTON_ACTIVE_OPACITY))
        .disabled_style(|s| s.bg(move || theme().muted).opacity(BUTTON_DISABLED_OPACITY))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .transition_colors()
        .duration(feedback_ms)
        .child(icon)
        .child(
            text(label)
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .style_when(compact, |s| s.hidden()),
        )
}
