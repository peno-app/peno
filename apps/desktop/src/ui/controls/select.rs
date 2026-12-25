//! Select triggers and app-styled select popups.

use nsh_base::theme;
use nsh_base::{SelectEntry, SelectEvent, SelectItem, select};
use nsh_core::prelude::*;

use super::quiet_trigger;
use super::tokens::{
    QUIET_TRIGGER_FONT_SIZE, QUIET_TRIGGER_HEIGHT, QUIET_TRIGGER_PADDING_X, QUIET_TRIGGER_RADIUS,
};
use super::{CHEVRON_DOWN_ICON, control_icon};

const CHEVRON_UP_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m18 15-6-6-6 6"/></svg>"#;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SelectSize {
    Regular,
    Compact,
}

impl SelectSize {
    fn height(self) -> f32 {
        match self {
            SelectSize::Regular => 40.0,
            SelectSize::Compact => QUIET_TRIGGER_HEIGHT,
        }
    }

    fn radius(self) -> f32 {
        match self {
            SelectSize::Regular => 10.0,
            SelectSize::Compact => QUIET_TRIGGER_RADIUS,
        }
    }

    fn padding(self) -> f32 {
        match self {
            SelectSize::Regular => 12.0,
            SelectSize::Compact => QUIET_TRIGGER_PADDING_X,
        }
    }

    fn font_size(self) -> f32 {
        match self {
            SelectSize::Regular => 13.5,
            SelectSize::Compact => QUIET_TRIGGER_FONT_SIZE,
        }
    }

    fn border_opacity(self) -> f32 {
        match self {
            SelectSize::Regular => 0.55,
            SelectSize::Compact => 0.30,
        }
    }

    fn hover(self) -> AdaptiveColor {
        match self {
            SelectSize::Regular => theme().muted.opacity(0.55),
            SelectSize::Compact => theme().foreground.opacity(0.10),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SelectTriggerTone {
    Outlined(SelectSize),
    Quiet,
}

pub(crate) fn select_trigger<T, U, V>(
    test_id: &str,
    tone: SelectTriggerTone,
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
    let (size, quiet) = match tone {
        SelectTriggerTone::Outlined(size) => (size, false),
        SelectTriggerTone::Quiet => (SelectSize::Compact, true),
    };
    let mut trigger = view()
        .test_id(test_id)
        .h(px(size.height()))
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .px(px(size.padding()))
        .rounded(px(size.radius()))
        .cursor_pointer();
    trigger = if quiet {
        quiet_trigger!(trigger, open.clone())
    } else {
        trigger
            .border_curve(BorderCurve::Continuous)
            .border_1()
            .border_color(move || theme().border.opacity(size.border_opacity()))
            .bg(move || match size {
                SelectSize::Regular => theme().background.opacity(0.75),
                SelectSize::Compact => theme().foreground.opacity(0.05),
            })
            .hover(move |s| s.bg(move || size.hover()))
            .transition_colors()
            .active(|s| s.opacity(0.75))
    };
    if full_width {
        trigger = trigger.w_full();
    }
    if let Some(leading) = leading {
        trigger = trigger.child(leading);
    }
    let label_text = text(label)
        .min_w(px(0.0))
        .text_size(px(size.font_size()))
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
) -> impl IntoElement {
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
            s.p(px(4.0))
                .rounded(px(12.0))
                .min_w(px(240.0))
                .border_1()
                .border_color(theme().border.opacity(0.45))
                .bg(theme().card.opacity(0.96))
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
