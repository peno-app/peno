//! Thinking blocks and pending thinking indicator.

use super::*;

/// One dot of the three-dot thinking wave: fades down and back up on a
/// loop, each dot a beat after the previous one.
pub(super) fn thinking_dot_spec(index: usize) -> MotionSpec {
    MotionSpec::new(
        KeyframeTiming::new(1100.0)
            .easing(Easing::EaseInOut)
            .delay(index as f32 * 160.0)
            .infinite(),
    )
    .values(MotionChannel::Opacity, [0.25, 1.0, 0.25])
}

fn thinking_label_for(item: &ItemData) -> String {
    match item {
        ItemData::Thinking {
            streaming,
            duration_ms,
            ..
        } => crate::i18n::process_labels().thinking(*streaming, *duration_ms),
        _ => String::new(),
    }
}

fn thinking_label(data: Signal<ItemData>) -> String {
    data.with(thinking_label_for)
}

pub(super) fn thinking_view(slot: ItemSlot) -> impl IntoElement {
    let data = slot.data;
    let open = slot.open;
    let streaming = computed(move || {
        data.with(|item| {
            matches!(
                item,
                ItemData::Thinking {
                    streaming: true,
                    ..
                }
            )
        })
    });
    // Decorative dots; native animation values, so they run on the UI
    // thread without rebuilding this row. `play` honors the system's
    // reduce-motion setting.
    let dots = [motion(), motion(), motion()];
    effect(move || {
        if streaming.get() && !reduce_motion() {
            for (index, dot) in dots.iter().enumerate() {
                dot.entering(thinking_dot_spec(index));
            }
        } else {
            for dot in &dots {
                dot.reset();
            }
        }
    });
    view().w_full().child(
        collapsible()
            .open(open)
            .reveal(move || !reduce_motion())
            .content(
                view().w_full().pl(px(BODY_INSET)).pb_2().child(
                    view()
                        .w_full()
                        .py(px(2.0))
                        .child(
                            view()
                                .w_full()
                                .rounded_xl()
                                .bg(move || theme().muted)
                                .px(px(12.0))
                                .py(px(10.0))
                                .child(
                                    text(move || {
                                        data.with(|item| match item {
                                            ItemData::Thinking { text, .. } => text.clone(),
                                            _ => String::new(),
                                        })
                                    })
                                    .text_size(px(13.0))
                                    .line_height(px(19.0))
                                    .text_color(move || theme().muted_foreground)
                                    .select_text(),
                                ),
                        ),
                ),
            )
            .child(
                RowButton::new(move || {
                    data.with(|item| match item {
                        ItemData::Thinking {
                            streaming: true, ..
                        } => crate::i18n::process_labels().thinking_progress().to_owned(),
                        _ => thinking_label_for(item),
                    })
                })
                .size(ControlSize::Md)
                .test_id(format!("thinking-step-{}", slot.key))
                .expanded(move || open.get())
                .on_press(move || open.update(|v| *v = !*v))
                .child(
                    view()
                        .flex_none()
                        .ml(px(-4.0))
                        .size(px(24.0))
                        .mr_6()
                        .rounded_full()
                        .bg(move || theme().background)
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .child(dynamic(move || {
                            if streaming.get() {
                                view()
                                    .flex_row()
                                    .items_center()
                                    .gap(px(3.0))
                                    .children(dots.iter().map(|dot| {
                                        view()
                                            .w(px(4.0))
                                            .h(px(4.0))
                                            .rounded(px(2.0))
                                            .bg(move || crate::ui::theme::brand_accent())
                                            .bind_motion(dot)
                                    }))
                                    .into_element()
                            } else {
                                view()
                                    .text_color(move || theme().muted_foreground)
                                    .child(stroke_icon(CIRCLE_CHECK_ICON, 15.0))
                                    .into_element()
                            }
                        })),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_row()
                        .items_center()
                        .gap(px(5.0))
                        .child(
                            text(move || thinking_label(data))
                                .flex_shrink(1.0)
                                .truncate()
                                .text_size(px(13.0))
                                .text_color(move || theme().muted_foreground),
                        )
                        .child(disclosure_chevron(open)),
                )
                .into_element(),
            ),
    )
}
