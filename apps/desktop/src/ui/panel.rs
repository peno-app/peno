//! Shared shell for management panes, including the native title-bar inset.

use nsh_base::{ButtonElement, button, theme};
use nsh_core::element::{ImageSrc, color, svg};
use nsh_core::prelude::*;
use std::fmt::Write;

use super::controls::control_icon;
use super::controls::{BUTTON_ACTIVE_OPACITY, BUTTON_DISABLED_OPACITY, feedback_ms};
use super::theme as ui_theme;

pub(super) const WARNING_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M10.4 4a1.8 1.8 0 0 1 3.2 0l8 14a2 2 0 0 1-1.6 3H4a2 2 0 0 1-1.6-3ZM12 9v5m0 3v.2"/></svg>"#;

pub(super) fn compact_header(width: Points, breakpoint: f32) -> bool {
    width - nsh_core::element::desktop::title_bar().right < px(breakpoint * font_scale())
}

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

pub(super) fn heading(
    title: impl Fn() -> String + 'static,
    detail: impl Fn() -> String + 'static,
) -> View {
    view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            text(title)
                .role(AccessibilityRole::Header)
                .accessibility_level(2)
                .text_size(px(26.0))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(
            text(detail)
                .text_sm()
                .text_color(move || theme().muted_foreground),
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

pub(super) fn empty(
    icon_id: &'static str,
    icon: &'static str,
    title: impl Fn() -> String + 'static,
    description: impl Fn() -> String + 'static,
) -> View {
    view().w_full().max_w(px(480.0)).self_center()
        .min_h(move || px((window().height.0 - 130.0).max(0.0)))
        .py_8().items_center().justify_center().gap_4()
        .child(view().test_id(icon_id)
            .w(px(280.0)).max_w(relative(1.0)).aspect_ratio(256.0 / 144.0)
            .items_center().justify_center()
            .child(svg(move || {
                let outline = color(theme().input).to_hex();
                let orange = color(ui_theme::brand_accent()).to_hex();
                let surface = color(theme().card).to_hex();
                let paper = color(theme().background).to_hex();
                let mut dots = String::new();
                for i in -6..=6 {
                    for j in -3..=3 {
                        if i * i + 3 * j * j < 42 {
                            let _ = write!(dots, r#"<circle cx="{}" cy="{}" r="1.15"/>"#, i * 20, j * 20);
                        }
                    }
                }
                ImageSrc::svg_markup(&format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 144"><g transform="translate(128 72)"><g fill="{outline}">{dots}</g><path d="M-66 38C-113 32-101-30-38-45S79-45 84-16" stroke="{outline}" fill="none" stroke-width="1.4" stroke-dasharray="3 5"/><circle cx="-85" cy="-22" r="5" fill="{orange}" stroke="{paper}" stroke-width="1.5"/><rect x="-45" y="-41" width="90" height="82" rx="20" fill="{surface}" stroke="{outline}" stroke-width="1.5"/><circle cx="77" cy="-37" r="9" fill="{orange}" stroke="{paper}" stroke-width="3"/></g></svg>"#))
            }).absolute().inset_0().w_full().h_full().accessible(false))
            .child(control_icon(icon, 48.0)))
        .child(text(title).role(AccessibilityRole::Header).accessibility_level(2)
            .text_size(px(27.0)).font_weight(FontWeight::SEMIBOLD).text_center())
        .child(text(description).text_base().text_center().text_color(move || theme().muted_foreground))
}
