//! Shared loading indicators for the message page: spinner status and skeleton placeholders.
use super::*;
use nsh_core::LiveRegion;

const ICON_LOADER: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M21 12a9 9 0 1 1-6.219-8.56"/></svg>"#;

const SKELETON_MS: f32 = 1200.;
const SKELETON_STAGGER_MS: f32 = 120.;

fn spinner(size: f32) -> AnyElement {
    let spin = motion();
    if !reduce_motion() {
        spin.play(MotionPreset::Spin);
    }
    view()
        .flex_none()
        .w(px(size))
        .h(px(size))
        .accessibility_elements_hidden(true)
        .bind_motion(&spin)
        .child(icon(ICON_LOADER, size, BLUE))
        .into_element()
}

fn accessible_status(
    label: impl Fn() -> String + 'static,
    content: impl IntoElement,
) -> AnyElement {
    view()
        .role(AccessibilityRole::Status)
        .accessible(true)
        .label(move || label())
        .accessibility_state(AccessibilityState {
            busy: true,
            ..AccessibilityState::default()
        })
        .accessibility_live_region(|| LiveRegion::Polite)
        .child(content)
        .into_element()
}

/// Compact inline status for list headers and footers (loading more, older history, etc.).
pub(crate) fn loading_status(
    test_id: &'static str,
    label: impl Fn() -> String + Copy + 'static,
) -> impl IntoElement {
    view().test_id(test_id).child(accessible_status(
        move || label(),
        view()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .child(spinner(14.))
            .child(text(move || label()).text_size(px(12.)).text_color(MUTED)),
    ))
}

/// Centered loading placeholder for a conversation that has no messages yet.
pub(crate) fn conversation_loading(
    test_id: &'static str,
    label: impl Fn() -> &'static str + Copy + 'static,
) -> impl IntoElement {
    view()
        .test_id(test_id)
        .w_full()
        .py(px(40.))
        .child(accessible_status(
            move || label().to_owned(),
            view()
                .w_full()
                .flex_col()
                .items_center()
                .gap(px(14.))
                .child(spinner(22.))
                .child(
                    text(move || label())
                        .text_size(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(MUTED)
                        .text_center(),
                )
                .child(
                    view()
                        .w_full()
                        .px(px(4.))
                        .pt(px(10.))
                        .flex_col()
                        .gap(px(12.))
                        .accessibility_elements_hidden(true)
                        .child(skeleton_bubble(false, 0.58, 0))
                        .child(skeleton_bubble(true, 0.80, 1))
                        .child(skeleton_bubble(true, 0.44, 2)),
                ),
        ))
}

fn skeleton_bubble(outgoing: bool, width_fraction: f32, index: usize) -> AnyElement {
    let bubble = view()
        .w(relative(width_fraction))
        .max_w(px(300.))
        .rounded(px(18.))
        .px(px(14.))
        .py(px(12.))
        .bg(MUTED.opacity(if outgoing { 0.10 } else { 0.07 }))
        .flex_col()
        .gap(px(8.))
        .child(skeleton_bar(0.9, index))
        .child(skeleton_bar(0.56, index + 1));

    view()
        .w_full()
        .flex_row()
        .when(!outgoing, |v| v.justify_start())
        .when(outgoing, |v| v.justify_end())
        .child(bubble)
        .into_element()
}

fn skeleton_bar(width_fraction: f32, order: usize) -> AnyElement {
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
        .w(relative(width_fraction))
        .h(px(9.))
        .rounded_full()
        .bg(MUTED.opacity(0.24))
        .bind_motion(&pulse)
        .into_element()
}
