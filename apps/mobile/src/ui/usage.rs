//! Shared controls for provider subscription usage cards.
use super::*;
use nsh_base::progress;

pub(crate) const ICON_REFRESH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/></svg>"#;

fn feedback() -> f32 {
    if reduce_motion() { 0. } else { INSTANT_MS }
}

pub(crate) fn percent_color(pct: u8) -> AdaptiveColor {
    match pct {
        pct if pct >= 90 => RED,
        pct if pct >= 70 => AMBER,
        _ => BLUE,
    }
}

pub(crate) fn plan_badge(plan: String) -> impl IntoElement {
    view()
        .px_2()
        .h(px(20.))
        .flex_row()
        .items_center()
        .rounded(px(6.))
        .bg(BLUE.opacity(0.08))
        .child(
            text(plan)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(BLUE),
        )
}

/// Compact pill chip in the inline usage strip (visual pill 34 pt inside a 48 pt touch row).
pub(crate) fn usage_chip(
    id: String,
    accessibility: impl Fn() -> String + 'static,
    press: impl Fn() + 'static,
    content: impl IntoElement,
) -> impl IntoElement {
    button()
        .test_id(&id)
        .min_h_12()
        .flex_none()
        .flex_row()
        .items_center()
        .rounded_full()
        .accessibility_label(move || Some(SharedString::from(accessibility())))
        .transition_opacity()
        .duration(feedback)
        .ease_out()
        .hover(|s| s.opacity(0.8))
        .active(|s| s.opacity(0.6))
        .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
        .on_press(press)
        .child(
            view()
                .h(px(32.))
                .flex_row()
                .items_center()
                .gap_1()
                .pl_2()
                .pr_2()
                .rounded_full()
                .border_1()
                .border_color(MUTED.opacity(0.16))
                .bg(PAPER)
                .child(content),
        )
}

pub(crate) fn refresh_icon_button(
    id: &str,
    label: impl Fn() -> String + 'static,
    loading: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .test_id(id)
        .min_w_11()
        .min_h_11()
        .w_11()
        .h_11()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .accessibility_label(move || Some(SharedString::from(label())))
        .disabled(loading)
        .transition_opacity()
        .duration(feedback)
        .ease_out()
        .active(|s| s.opacity(0.6))
        .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
        .disabled_style(|s| s.opacity(0.45))
        .on_press(press)
        .child(
            when(
                move || loading(),
                move || {
                    view()
                        .size(px(14.))
                        .rounded_full()
                        .border(px(1.5))
                        .border_color(BLUE.opacity(0.28))
                        .border_t_color(BLUE)
                        .when(!reduce_motion(), |v| {
                            v.animation(KeyframeAnimation::new(Keyframes::Spin).frame_rate(30.0))
                        })
                },
            )
            .otherwise(move || view().size(px(14.)).child(icon(ICON_REFRESH, 14., MUTED))),
        )
}

pub(crate) fn usage_bar(value: f32, tone: AdaptiveColor, label: String) -> impl IntoElement {
    progress()
        .w_full()
        .value(value)
        .accessibility_label(Some(SharedString::from(label)))
        .track_style(move |s| {
            s.w_full()
                .h(px(5.))
                .rounded_full()
                .bg(MUTED.opacity(0.14))
                .overflow_hidden()
        })
        .indicator_style(move |s| {
            let s = s.h_full().rounded_full().bg(tone);
            if reduce_motion() {
                s
            } else {
                s.transition_all().duration(180.).ease_out()
            }
        })
}
