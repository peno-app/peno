//! Select triggers and app-styled select popups.

use nsh_base::theme;
use nsh_base::{SelectElement, SelectEntry, SelectEvent, SelectItem, select};
use nsh_core::prelude::*;

use super::quiet_trigger;
use super::tokens::{
    QUIET_TRIGGER_FONT_SIZE, QUIET_TRIGGER_HEIGHT, QUIET_TRIGGER_PADDING_X, QUIET_TRIGGER_RADIUS,
};
use super::{CHEVRON_DOWN_ICON, control_icon};

const CHEVRON_UP_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m18 15-6-6-6 6"/></svg>"#;

pub(crate) fn select_trigger<T, U, V>(
    test_id: &str,
    full_width: bool,
    open: T,
    label: U,
    leading: Option<AnyElement>,
    label_color: V,
) -> impl IntoElement + use<T, U, V>
where
    T: Fn() -> bool + Clone + 'static,
    U: Fn() -> String + 'static,
    V: Fn() -> AdaptiveColor + 'static,
{
    let mut trigger = view()
        .test_id(test_id)
        .h(px(QUIET_TRIGGER_HEIGHT))
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .px(px(QUIET_TRIGGER_PADDING_X))
        .rounded(px(QUIET_TRIGGER_RADIUS));
    trigger = quiet_trigger!(trigger, open.clone());
    if full_width {
        trigger = trigger.w_full();
    }
    if let Some(leading) = leading {
        trigger = trigger.child(leading);
    }
    let label_text = text(label)
        .min_w(px(0.0))
        .text_size(px(QUIET_TRIGGER_FONT_SIZE))
        .font_weight(FontWeight::MEDIUM)
        .text_color(label_color)
        .truncate();
    let label_text = if full_width {
        label_text.flex_1()
    } else {
        label_text
    };
    trigger.child(label_text).child(
        view()
            .flex_none()
            .text_color(move || theme().muted_foreground)
            .child(dynamic(move || {
                control_icon(
                    if open() {
                        CHEVRON_UP_ICON
                    } else {
                        CHEVRON_DOWN_ICON
                    },
                    14.0,
                )
                .into_element()
            })),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn app_select(
    open: Signal<bool>,
    full_width: bool,
    items: impl Fn() -> Vec<SelectItem> + 'static,
    value: impl Fn() -> Option<SharedString> + 'static,
    on_change: impl Fn(&Option<SharedString>) + 'static,
    on_open: impl Fn(bool) + 'static,
    accessibility_label: impl Fn() -> Option<SharedString> + 'static,
    empty_label: impl Fn() -> String + 'static,
    render_item: impl Fn(&SelectEntry) -> AnyElement + 'static,
    trigger: impl IntoElement,
) -> SelectElement {
    let picker = select()
        .items(items)
        .value(value)
        .open(move || Some(open.get()))
        .on_open_change(move |event: &SelectEvent| {
            if let SelectEvent::OpenChange(next, _) = event {
                open.set(*next);
                on_open(*next);
            }
        })
        .on_change(on_change)
        .accessibility_label(accessibility_label)
        .item_class("rounded-[8px] focus:bg-accent")
        .popup_style(|s| {
            s.p(px(6.0))
                .rounded(px(14.0))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(theme().border)
                .bg(theme().popover)
                .shadow_md()
        })
        .empty(
            view().px(px(10.0)).py(px(10.0)).child(
                text(empty_label)
                    .text_size(px(12.5))
                    .text_color(move || theme().muted_foreground),
            ),
        )
        .render_item(render_item)
        .trigger(trigger);
    if full_width { picker.w_full() } else { picker }
}
