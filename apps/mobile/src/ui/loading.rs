//! Conversation progress, from the small process mark to the empty history placeholder.
#[cfg(test)]
use super::*;
#[cfg(test)]
use nsh_core::LiveRegion;

/// Peno brand open-ring artwork as an SVG data URI (artwork, not a UI icon).
#[cfg(test)]
const SIGNAL: &str = "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24' fill='none' stroke='currentColor' stroke-width='2.3' stroke-linecap='round'%3E%3Cpath d='M14.5 3.65A8.6 8.6 0 1 0 20.4 11'/%3E%3C/svg%3E";
#[cfg(test)]
const SKELETON_MS: f32 = 1200.;
#[cfg(test)]
const SKELETON_STAGGER_MS: f32 = 120.;

/// The broken ring and orange point move as one. Settled processes keep the same mark at rest.
#[cfg(test)]
pub(crate) fn signal_mark(size: f32, foreground: AdaptiveColor, running: bool) -> impl IntoElement {
    let spin = motion();
    if running && !reduce_motion() {
        spin.play(MotionPreset::Spin);
    }
    view()
        .flex_none()
        .relative()
        .size(px(size))
        .accessibility_elements_hidden(true)
        .bind_motion(&spin)
        .child(icon(SIGNAL, size, foreground))
        .child(
            view()
                .absolute()
                .top(px(size * 0.16))
                .right(px(size * 0.125))
                .size(px(size * 0.2))
                .rounded_full()
                .bg(BRAND_ORANGE),
        )
}

#[cfg(test)]
fn accessible_status(
    label: impl Fn() -> String + 'static,
    content: impl IntoElement,
) -> impl IntoElement {
    view()
        .role(AccessibilityRole::Status)
        .accessible(true)
        .label(label)
        .accessibility_state(AccessibilityState {
            busy: true,
            ..AccessibilityState::default()
        })
        .accessibility_live_region(|| LiveRegion::Polite)
        .child(content)
}

#[cfg(test)]
pub(crate) fn loading_status(
    test_id: &'static str,
    label: impl Fn() -> String + Copy + 'static,
) -> impl IntoElement {
    view().test_id(test_id).child(accessible_status(
        label,
        view()
            .flex_row()
            .items_center()
            .gap_3()
            .child(signal_mark(19., INK, true))
            .child(text(label).text_sm().text_color(MUTED)),
    ))
}

#[cfg(test)]
pub(crate) fn conversation_loading(
    test_id: &'static str,
    label: impl Fn() -> &'static str + Copy + 'static,
) -> impl IntoElement {
    view()
        .test_id(test_id)
        .w_full()
        .px_5()
        .pt(move || px(((window().height.0 - keyboard_height().0) * 0.135).min(114.)))
        .child(accessible_status(
            move || label().to_owned(),
            view()
                .w_full()
                .items_center()
                .gap_6()
                .child(signal_mark(36., INK, true))
                .child(
                    text(label)
                        .text_size(px(17.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(MUTED)
                        .text_center(),
                )
                .child(
                    view()
                        .w_full()
                        .pt_8()
                        .gap_6()
                        .accessibility_elements_hidden(true)
                        .child(skeleton_bubble(true, 0.62, 0))
                        .child(skeleton_bubble(false, 0.79, 1))
                        .child(skeleton_bubble(true, 0.53, 2)),
                ),
        ))
}

#[cfg(test)]
fn skeleton_bubble(outgoing: bool, fraction: f32, index: usize) -> impl IntoElement {
    view()
        .w_full()
        .flex_row()
        .when(outgoing, |v| v.justify_end())
        .child(
            view()
                .test_id("chat-loading-bubble")
                .w(relative(fraction))
                .max_w(px(300.))
                .rounded(px(18.))
                .px_4()
                .py_5()
                .bg(SIDE)
                .gap_4()
                .child(skeleton_bar(0.93, index))
                .child(skeleton_bar(0.76, index + 1)),
        )
}

#[cfg(test)]
fn skeleton_bar(fraction: f32, order: usize) -> impl IntoElement {
    let pulse = motion();
    if !reduce_motion() {
        pulse.entering(
            MotionSpec::new(
                KeyframeTiming::new(SKELETON_MS)
                    .easing(Easing::EaseInOut)
                    .delay(order as f32 * SKELETON_STAGGER_MS)
                    .infinite(),
            )
            .values(MotionChannel::Opacity, [0.45, 1., 0.45]),
        );
    }
    view()
        .w(relative(fraction))
        .h(px(10.))
        .rounded_full()
        .bg(BORDER)
        .bind_motion(&pulse)
}
