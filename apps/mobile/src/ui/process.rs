//! The same disclosure geometry for a process group, a thought and a tool call.
use super::*;
use nsh_base::collapsible;
use nsh_core::platform::Os;

const CHECK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="m9 12 2 2 4-4"/></svg>"#;
const FAILED: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="12" cy="12" r="10"/><path d="m15 9-6 6M9 9l6 6"/></svg>"#;
const ALERT: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="12" cy="12" r="10"/><path d="M12 8v4m0 4h.01"/></svg>"#;
const STOPPED: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="12" cy="12" r="10"/><path d="m4.9 4.9 14.2 14.2"/></svg>"#;
const LOADER: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M21 12a9 9 0 1 1-6.219-8.56"/></svg>"#;
const WAVE_MS: f32 = 1100.;
const STAGGER_MS: f32 = 160.;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Indicator {
    Done,
    Thinking,
    Running,
    Approval,
    Failed,
    Stopped,
}

#[derive(Clone, PartialEq)]
pub(crate) struct Header {
    pub title: String,
    pub detail: Option<String>,
    pub accessible: String,
    pub indicator: Indicator,
    pub alert: bool,
    pub can_toggle: bool,
}

fn title_color(header: &Header) -> AdaptiveColor {
    if header.alert { RED } else { INK }
}

fn indicator_color(state: Indicator) -> AdaptiveColor {
    match state {
        Indicator::Done => GREEN,
        Indicator::Approval | Indicator::Failed => RED,
        Indicator::Running | Indicator::Thinking => BLUE,
        Indicator::Stopped => MUTED,
    }
}

fn indicator(state: Indicator) -> AnyElement {
    match state {
        Indicator::Done => icon(CHECK, 15., GREEN).into_element(),
        Indicator::Approval => icon(ALERT, 16., RED).into_element(),
        Indicator::Failed => icon(FAILED, 16., RED).into_element(),
        Indicator::Stopped => icon(STOPPED, 15., MUTED).into_element(),
        Indicator::Running => {
            let spin = motion();
            if !reduce_motion() {
                spin.play(MotionPreset::Spin);
            }
            view()
                .bind_motion(&spin)
                .child(icon(LOADER, 15., BLUE))
                .into_element()
        }
        Indicator::Thinking => view()
            .flex_row()
            .gap(px(3.))
            .children((0..3).map(|index| {
                let dot = motion();
                if !reduce_motion() {
                    dot.entering(
                        MotionSpec::new(
                            KeyframeTiming::new(WAVE_MS)
                                .easing(Easing::EaseInOut)
                                .delay(index as f32 * STAGGER_MS)
                                .infinite(),
                        )
                        .values(MotionChannel::Opacity, [0.25, 1., 0.25]),
                    );
                }
                view().w_1().h_1().rounded_full().bg(BLUE).bind_motion(&dot)
            }))
            .into_element(),
    }
}

/// The hairline runs directly below the center of the parent status icon.
pub(crate) fn branch(content: impl IntoElement) -> impl IntoElement {
    view().w_full().pl_3().pb_1().child(
        view()
            .w_full()
            .border_l_1()
            .border_color(MUTED.opacity(0.24))
            .pl_3()
            .child(content),
    )
}

pub(crate) fn details(content: impl IntoElement) -> impl IntoElement {
    branch(
        view()
            .w_full()
            .rounded_lg()
            .bg(MUTED.opacity(0.08))
            .px_3()
            .py_2()
            .gap_2()
            .child(content),
    )
}

pub(crate) fn disclosure(
    test_id: &'static str,
    header: Memo<Header>,
    open: Memo<bool>,
    toggle: impl Fn() + 'static,
    content: impl IntoElement,
    preview: Option<AnyElement>,
) -> impl IntoElement {
    let state = computed(move || header.with(|h| h.indicator));
    let enabled = computed(move || header.with(|h| h.can_toggle));
    let trigger = button()
        .test_id(test_id)
        .w_full()
        .min_h(px(if os() == Os::Android { 50. } else { 46. }))
        .flex_row()
        .items_center()
        .px(px(10.))
        .gap_2()
        .rounded(px(12.))
        .transition_colors()
        .duration(move || if reduce_motion() { 0. } else { INSTANT_MS })
        .ease_out()
        .hover(|s| s.bg(MUTED.opacity(0.05)))
        .active(|s| s.bg(BLUE.opacity(0.08)))
        .focus_visible(|s| s.outline(px(2.)).outline_color(BLUE))
        .disabled(move || !enabled.get())
        .expanded(move || (enabled.get() || open.get()).then(|| open.get()))
        .accessibility_label(move || {
            Some(SharedString::from(header.with(|h| h.accessible.clone())))
        })
        .on_press(toggle)
        .child(
            view()
                .flex_none()
                .size(px(28.))
                .rounded(px(9.))
                .items_center()
                .justify_center()
                .bg(move || indicator_color(state.get()).opacity(0.10))
                .child(dynamic(move || indicator(state.get()))),
        )
        .child(
            view()
                .flex_shrink(1.)
                .min_w_0()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    text(move || header.with(|h| h.title.clone()))
                        .flex_shrink(1.)
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || header.with(title_color)),
                )
                .child(when(
                    move || header.with(|h| h.detail.is_some()),
                    move || {
                        text(move || header.with(|h| h.detail.clone().unwrap_or_default()))
                            .flex_shrink(1.)
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(move || header.with(|h| if h.alert { RED } else { MUTED }))
                    },
                )),
        )
        .child(when(enabled, move || {
            view()
                .test_id("chat-disclosure-chevron")
                .flex_none()
                .transition_transform()
                .duration(move || if reduce_motion() { 0. } else { CHEVRON_MS })
                .ease_out()
                .rotate(move || deg(if open.get() { 90. } else { 0. }))
                .child(icon(ICON_CHEVRON_RIGHT, 14., MUTED))
        }));
    view()
        .w_full()
        .my(px(4.))
        .rounded(px(16.))
        .bg(PANEL)
        .border_1()
        .border_color(MUTED.opacity(0.13))
        .px(px(4.))
        .py(px(4.))
        .overflow_hidden()
        .child(
            collapsible()
                .w_full()
                .open(open)
                .reveal(true)
                .child(trigger)
                .child(preview)
                .content(content),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_color_is_red_only_for_alert_headers() {
        for indicator in [
            Indicator::Done,
            Indicator::Thinking,
            Indicator::Running,
            Indicator::Approval,
            Indicator::Failed,
            Indicator::Stopped,
        ] {
            let mut header = Header {
                title: String::new(),
                detail: None,
                accessible: String::new(),
                indicator,
                alert: false,
                can_toggle: false,
            };
            assert_eq!(title_color(&header), INK);
            header.alert = true;
            assert_eq!(title_color(&header), RED);
        }
    }
}
