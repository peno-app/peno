//! Reading-surface disclosures for process summaries and individual steps.
#[cfg(test)]
use super::*;
#[cfg(test)]
use nsh_base::ButtonElement;
#[cfg(test)]
use nsh_base::collapsible;
use peno_chat_presentation::ToolAction;

#[cfg(test)]
pub(crate) const PEN: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m4 16-1 5 5-1L21 7l-4-4ZM14 6l4 4"/></svg>"#;
#[cfg(test)]
const TERMINAL: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m4 5 7 7-7 7m9-1h7"/></svg>"#;
#[cfg(test)]
const STOPPED: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="12" cy="12" r="10"/><path d="m4.9 4.9 14.2 14.2"/></svg>"#;
#[cfg(test)]
const WAVE_MS: f32 = 1100.;
#[cfg(test)]
const STAGGER_MS: f32 = 160.;
#[cfg(test)]
const COPY_FEEDBACK: Duration = Duration::from_millis(1600);
#[cfg(test)]
const STEP_HEIGHT: f32 = 48.;
#[cfg(test)]
const MARK_SIZE: f32 = 28.;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Indicator {
    Done,
    Thinking,
    Running,
    Approval,
    Failed,
    Stopped,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Group,
    Thought,
    Tool(ToolAction),
}

#[derive(Clone, PartialEq)]
pub(crate) struct Header {
    pub kind: Kind,
    pub title: String,
    pub detail: Option<String>,
    pub accessible: String,
    pub indicator: Indicator,
    pub alert: bool,
    pub can_toggle: bool,
}

#[cfg(test)]
fn title_color(header: &Header) -> AdaptiveColor {
    if header.alert { RED } else { INK }
}

#[cfg(test)]
pub(crate) fn preview_step(label: impl Fn() -> String + 'static) -> impl IntoElement {
    view()
        .w_full()
        .flex_row()
        .items_center()
        .gap_2()
        .py_1()
        .child(
            view()
                .flex_none()
                .size(px(MARK_SIZE))
                .items_center()
                .justify_center()
                .accessibility_elements_hidden(true)
                .child(view().size(px(5.)).rounded_full().bg(MUTED)),
        )
        .child(
            text(label)
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                .text_color(MUTED),
        )
}

/// Compact chat actions share the app's focus, motion and disabled treatments.
#[cfg(test)]
pub(crate) fn chat_button(id: &str) -> ButtonElement {
    row_control(id).min_w_12().rounded_xl()
}

#[cfg(test)]
pub(crate) fn copy_button(
    id: &str,
    code: bool,
    source: impl Fn() -> String + 'static,
) -> impl IntoElement {
    if code {
        copy_action(id, "Copy code", "复制代码", false, source)
    } else {
        copy_action(id, "Copy reply", "复制回复", true, source)
    }
}

#[cfg(test)]
pub(crate) fn copy_message_button(
    id: &str,
    source: impl Fn() -> String + 'static,
) -> impl IntoElement {
    copy_action(id, "Copy message", "复制消息", true, source)
}

#[cfg(test)]
fn copy_action(
    id: &str,
    label_en: &'static str,
    label_zh: &'static str,
    show_text: bool,
    source: impl Fn() -> String + 'static,
) -> impl IntoElement {
    let result = signal(None::<bool>);
    let pending = stored(None::<Spawned<()>>);
    let copy = move || {
        let value = source();
        if value.is_empty() {
            return;
        }
        if let Some(task) = pending.replace(None) {
            task.cancel();
        }
        let write = set_clipboard_text(value);
        pending.replace(Some(spawn(async move {
            // Mobile platforms acknowledge the request without reading the clipboard back.
            let success = write.await != ClipboardWrite::Failed;
            result.set(Some(success));
            announce_for_accessibility(i18n::copy_result(success));
            timer(COPY_FEEDBACK).await;
            result.set(None);
        })));
    };
    let glyph = move |state, mark, color| {
        view()
            .absolute()
            .inset_0()
            .transition_opacity()
            .duration(feedback_ms)
            .ease_out()
            .opacity(move || f32::from(result.get() == state))
            .child(icon(mark, 17., color))
    };
    chat_button(id)
        .accessibility_label(move || {
            let action = tr(label_en, label_zh);
            Some(match result.get() {
                None => action.into(),
                Some(ok) => format!("{action} — {}", i18n::copy_result(ok)).into(),
            })
        })
        .justify_center()
        .gap_2()
        .on_press(copy)
        .child(
            view()
                .relative()
                .size(px(17.))
                .accessibility_elements_hidden(true)
                .child(glyph(None, ICON_COPY_LOG, MUTED))
                .child(glyph(Some(true), ICON_CHECK, GREEN))
                .child(glyph(Some(false), ICON_WARNING, RED)),
        )
        .child(show_text.then(|| {
            text(move || {
                result
                    .get()
                    .map(i18n::copy_result)
                    .unwrap_or_else(|| tr("Copy", "复制"))
            })
            .text_sm()
            .text_color(move || match result.get() {
                None => MUTED,
                Some(true) => GREEN,
                Some(false) => RED,
            })
        }))
}

#[cfg(test)]
fn indicator(state: Indicator) -> AnyElement {
    match state {
        Indicator::Done => icon(ICON_CHECK, 17., GREEN).into_element(),
        Indicator::Approval => icon(ICON_SHIELD_CHECK, 18., BLUE).into_element(),
        Indicator::Failed => icon(ICON_WARNING, 18., RED).into_element(),
        Indicator::Stopped => icon(STOPPED, 17., MUTED).into_element(),
        Indicator::Running => loading::signal_mark(17., INK, true).into_element(),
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

#[cfg(test)]
fn mark(kind: Kind, state: Indicator) -> AnyElement {
    match kind {
        Kind::Group => loading::signal_mark(21., INK, state == Indicator::Running).into_element(),
        Kind::Tool(action) => icon(
            match action {
                ToolAction::Read | ToolAction::Search | ToolAction::Fetch => sessions::ICON_SEARCH,
                ToolAction::Write | ToolAction::Edit => PEN,
                ToolAction::Run => TERMINAL,
                ToolAction::Other | ToolAction::Delegate => ICON_SPARK,
            },
            18.,
            MUTED,
        )
        .into_element(),
        Kind::Thought => icon(ICON_SPARK, 18., MUTED).into_element(),
    }
}

/// The rail passes behind the paper masks on the leading glyphs, never through their strokes.
#[cfg(test)]
pub(crate) fn branch(content: impl IntoElement) -> impl IntoElement {
    view()
        .w_full()
        .relative()
        .child(
            view()
                .absolute()
                .left(px(MARK_SIZE / 2. - 0.75))
                .top(px(STEP_HEIGHT / 2.))
                .bottom(px(STEP_HEIGHT / 2.))
                .w(px(1.5))
                .bg(OUTLINE)
                .accessibility_elements_hidden(true),
        )
        .child(content)
}

#[cfg(test)]
pub(crate) fn details(terminal: Memo<bool>, content: impl IntoElement) -> impl IntoElement {
    view().w_full().py_3().bg(PAPER).child(
        view()
            .w_full()
            .rounded_2xl()
            .p_4()
            .test_id("chat-step-detail")
            .bg(move || if terminal.get() { HERO_DARK } else { SIDE })
            .child(content),
    )
}

#[cfg(test)]
pub(crate) fn disclosure(
    test_id: &'static str,
    header: Memo<Header>,
    open: Memo<bool>,
    toggle: impl Fn() + 'static,
    content: impl IntoElement,
    preview: Option<AnyElement>,
) -> impl IntoElement {
    let state = computed(move || header.with(|h| h.indicator));
    let kind = computed(move || header.with(|h| h.kind));
    let enabled = computed(move || header.with(|h| h.can_toggle));
    let accent = move || header.with(title_color);
    let trigger = chat_button(test_id)
        .w_full()
        .min_h(px(STEP_HEIGHT))
        .flex_row()
        .gap_2()
        .pr_2()
        .disabled(move || !enabled.get())
        // Non-interactive steps (including pending approvals) still convey a live status.
        .disabled_style(|s| s.opacity(1.))
        .expanded(move || (enabled.get() || open.get()).then(|| open.get()))
        .accessibility_hint(move || {
            enabled
                .get()
                .then(|| i18n::process_disclosure(open.get()).into())
        })
        .accessibility_label(move || {
            Some(SharedString::from(header.with(|h| h.accessible.clone())))
        })
        .on_press(toggle)
        .child(
            view()
                .flex_none()
                .size(px(MARK_SIZE))
                .rounded_full()
                .bg(PAPER)
                .items_center()
                .justify_center()
                .accessibility_elements_hidden(true)
                .child(dynamic(move || mark(kind.get(), state.get()))),
        )
        .child(
            view()
                .flex_1()
                .min_w_0()
                .flex_row()
                .items_center()
                .gap_3()
                .child(
                    text(move || header.with(|h| h.title.clone()))
                        .flex_shrink(1.)
                        .min_w_0()
                        .truncate()
                        .text_size(px(15.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(accent),
                )
                .child(when(
                    move || header.with(|h| h.detail.is_some()),
                    move || {
                        text(move || header.with(|h| h.detail.clone().unwrap_or_default()))
                            .flex_shrink(1.)
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .text_color(move || {
                                if header.with(|h| h.alert) {
                                    accent()
                                } else {
                                    MUTED
                                }
                            })
                    },
                )),
        )
        .child(
            view()
                .flex_none()
                .flex_row()
                .items_center()
                .gap_1()
                .accessibility_elements_hidden(true)
                .child(when(
                    move || {
                        !enabled.get()
                            || matches!(kind.get(), Kind::Tool(_))
                            || state.get() == Indicator::Thinking
                    },
                    move || dynamic(move || indicator(state.get())),
                ))
                .child(when(
                    move || enabled.get() && kind.get() == Kind::Thought,
                    move || {
                        text(move || i18n::process_disclosure(open.get()))
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(BLUE)
                    },
                ))
                .child(when(enabled, move || {
                    view()
                        .size(px(20.))
                        .items_center()
                        .justify_center()
                        .app_class(Some("rtl:-scale-x-100".into()))
                        .child(
                            view()
                                .test_id("chat-disclosure-chevron")
                                .transition_transform()
                                .duration(|| if reduce_motion() { 0. } else { CHEVRON_MS })
                                .ease_out()
                                .rotate(move || deg(if open.get() { 90. } else { 0. }))
                                .child(icon(ICON_CHEVRON_RIGHT, 17., move || {
                                    if kind.get() == Kind::Thought {
                                        BLUE
                                    } else {
                                        MUTED
                                    }
                                })),
                        )
                })),
        );
    // A spring-clipped region can span several screens. Let the list lay it
    // out once; only the disclosure chevron needs to animate.
    collapsible()
        .w_full()
        .open(open)
        .reveal(false)
        .child(trigger)
        .child(preview)
        .content(content)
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
                kind: Kind::Group,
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
