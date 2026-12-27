//! Segmented radio control.

use std::rc::Rc;

use nsh_base::theme;
use nsh_base::{radio, radio_group};
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use super::control_icon;
use crate::i18n::tr;

pub(crate) struct SegmentedOption<T> {
    pub value: T,
    pub test_id: &'static str,
    pub label_en: &'static str,
    pub label_zh: &'static str,
    pub icon: Option<&'static str>,
}

const SEGMENT_GAP: f32 = 3.0;
const SEGMENT_PADDING: f32 = 4.0;

pub(crate) fn segmented_control<T: Copy + PartialEq + 'static>(
    group_en: &'static str,
    group_zh: &'static str,
    selected: impl Fn() -> T + Copy + 'static,
    on_select: impl Fn(T) + 'static,
    options: Vec<SegmentedOption<T>>,
) -> impl IntoElement {
    let inner_width = signal(Points::ZERO);
    let values: Vec<T> = options.iter().map(|option| option.value).collect();
    let count = values.len().max(1) as f32;
    let segment_width = move || {
        let width = inner_width.get().0;
        if width <= 0.0 {
            0.0
        } else {
            (width - SEGMENT_GAP * (count - 1.0)) / count
        }
    };
    let offset = move || {
        let selected = selected();
        let index = values
            .iter()
            .position(|value| *value == selected)
            .unwrap_or(0) as f32;
        index * (segment_width() + SEGMENT_GAP)
    };
    let on_select: Rc<dyn Fn(T)> = Rc::new(on_select);
    view()
        .relative()
        .w_full()
        .p(px(SEGMENT_PADDING))
        .rounded(px(13.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().muted)
        .child(
            view()
                .absolute()
                .left(px(SEGMENT_PADDING))
                .top(px(SEGMENT_PADDING))
                .bottom(px(SEGMENT_PADDING))
                .w(move || px(segment_width()))
                .rounded(px(9.0))
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().card)
                .opacity(move || {
                    if inner_width.get().0 > 0.0 {
                        1.0_f32
                    } else {
                        0.0_f32
                    }
                })
                .translate_x(move || px(offset()))
                .transition()
                .duration(move || if reduce_motion() { 0.0_f32 } else { 180.0 })
                .pointer_events(PointerEvents::None),
        )
        .child(
            radio_group()
                .axis(Axis::Horizontal)
                .accessibility_label(move || Some(SharedString::from(tr(group_en, group_zh))))
                .w_full()
                .flex_row()
                .gap(px(SEGMENT_GAP))
                .on_layout(move |frame: &Bounds<Points>| inner_width.set(frame.size.width))
                .children(options.into_iter().map(|option| {
                    let value = option.value;
                    let on_select = on_select.clone();
                    segment_radio(
                        option,
                        group_en,
                        group_zh,
                        move || selected() == value,
                        on_select,
                    )
                })),
        )
}

fn segment_radio<T: Copy + PartialEq + 'static>(
    option: SegmentedOption<T>,
    group_en: &'static str,
    group_zh: &'static str,
    selected: impl Fn() -> bool + Copy + 'static,
    on_select: Rc<dyn Fn(T)>,
) -> impl IntoElement {
    let SegmentedOption {
        value,
        test_id,
        label_en,
        label_zh,
        icon: icon_markup,
    } = option;
    let mut radio = radio()
        .test_id(test_id)
        .checked(selected)
        .accessibility_label(move || {
            Some(SharedString::from(format!(
                "{}: {}",
                tr(group_en, group_zh),
                tr(label_en, label_zh)
            )))
        })
        .on_change(move |checked: &bool| {
            if *checked {
                on_select(value);
            }
        })
        .flex_1()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .py(px(8.0))
        .px(px(10.0))
        .rounded(px(9.0))
        .border_1()
        .border_color(AdaptiveColor::TRANSPARENT)
        .hover(|s| s.opacity(0.85))
        .active(|s| s.opacity(0.65))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring));
    if let Some(markup) = icon_markup {
        radio = radio.child(
            view()
                .text_color(move || {
                    if selected() {
                        theme().foreground
                    } else {
                        theme().muted_foreground
                    }
                })
                .transition_colors()
                .child(control_icon(markup, 14.0)),
        );
    }
    radio.child(
        text(move || tr(label_en, label_zh))
            .text_size(px(12.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(move || {
                if selected() {
                    theme().foreground
                } else {
                    theme().muted_foreground
                }
            })
            .transition_colors(),
    )
}
