//! Shared interactive controls and option rows.
//!
//! Pages keep their own layout, but selects, switches, segmented controls,
//! buttons and option rows come from here so density variants stay coherent.

use std::rc::Rc;

use nsh_base::button;
use nsh_base::theme;
use nsh_base::{
    SelectEntry, SelectEvent, SelectItem, SwitchElement, radio, radio_group, select, switch,
};
use nsh_core::element::{ImageSrc, svg};
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use crate::agent::icons::provider_icon;
use crate::agent::provider::ProviderKind;
use crate::i18n::tr;

pub(crate) const FIELD_HEIGHT: f32 = 40.0;
pub(crate) const FIELD_RADIUS: f32 = 10.0;
pub(crate) const FIELD_BORDER_OPACITY: f32 = 0.55;

/// A named in-window modal dialog with a dimmed backdrop and a centered card.
/// Escape, the back button and the platform's close action call `on_close`.
pub(crate) fn modal_dialog<F, L, E>(
    test_id: &'static str,
    label: L,
    on_close: F,
    card: E,
) -> impl IntoElement
where
    F: Fn() + Clone + 'static,
    L: IntoReactive<SharedString> + 'static,
    E: IntoElement,
{
    nsh_base::dialog()
        .test_id(test_id)
        .label(label)
        .animation(if reduce_motion() {
            nsh_core::ModalAnimation::None
        } else {
            nsh_core::ModalAnimation::Fade
        })
        .close_on_escape(true)
        .on_cancel(on_close.clone())
        .on_close(on_close)
        .child(
            view()
                .flex_1()
                .w_full()
                .h_full()
                .relative()
                .flex_col()
                .items_center()
                .justify_center()
                .child(
                    view()
                        .absolute()
                        .inset_0()
                        .bg(AdaptiveColor::rgb(0x000000, 0x000000).opacity(0.42)),
                )
                .child(card),
        )
}

/// The top bar shared by form dialogs: title and a close button.
pub(crate) fn modal_header<T, F>(
    title: T,
    close_test_id: &'static str,
    on_close: F,
) -> impl IntoElement
where
    T: IntoReactive<SharedString> + 'static,
    F: Fn() + 'static,
{
    view()
        .w_full()
        .h(px(52.0))
        .flex_none()
        .px(px(20.0))
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .border_b_1()
        .border_b_color(move || theme().border.opacity(0.35))
        .child(
            text(title)
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(15.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground)
                .truncate(),
        )
        .child(icon_button(
            close_test_id,
            move || tr("Close", "关闭").to_owned(),
            28.0,
            on_close,
            text("×").text_size(px(16.0)),
        ))
}

pub(crate) const QUIET_TRIGGER_HEIGHT: f32 = 32.0;
pub(crate) const QUIET_TRIGGER_RADIUS: f32 = 9.0;
pub(crate) const QUIET_TRIGGER_PADDING_X: f32 = 10.0;
pub(crate) const QUIET_TRIGGER_FONT_SIZE: f32 = 12.0;
pub(crate) const QUIET_TRIGGER_BORDER_OPACITY: f32 = 0.45;
pub(crate) const QUIET_TRIGGER_HOVER_BG_OPACITY: f32 = 0.05;
pub(crate) const QUIET_TRIGGER_ACTIVE_OPACITY: f32 = 0.7;

/// Applies the quiet trigger chrome used by composer action controls: no border
/// or fill at rest, border and subtle fill on hover, border and accent fill
/// while open. Works on views and buttons alike.
macro_rules! quiet_trigger {
    ($trigger:expr, $open:expr) => {{
        let open = $open;
        let border_open = open.clone();
        let bg_open = open.clone();
        $trigger
            .border_curve(nsh_core::element::BorderCurve::Continuous)
            .border_1()
            .border_color(move || {
                if border_open() {
                    nsh_base::theme()
                        .border
                        .opacity($crate::ui::controls::QUIET_TRIGGER_BORDER_OPACITY)
                } else {
                    nsh_core::element::AdaptiveColor::TRANSPARENT
                }
            })
            .bg(move || {
                if bg_open() {
                    nsh_base::theme().accent
                } else {
                    nsh_core::element::AdaptiveColor::TRANSPARENT
                }
            })
            .hover(move |s| {
                s.border_color(move || {
                    nsh_base::theme()
                        .border
                        .opacity($crate::ui::controls::QUIET_TRIGGER_BORDER_OPACITY)
                })
                .bg(move || {
                    if open() {
                        nsh_base::theme().accent
                    } else {
                        nsh_base::theme()
                            .foreground
                            .opacity($crate::ui::controls::QUIET_TRIGGER_HOVER_BG_OPACITY)
                    }
                })
            })
            .transition_colors()
            .active(|s| s.opacity($crate::ui::controls::QUIET_TRIGGER_ACTIVE_OPACITY))
    }};
}
pub(crate) use quiet_trigger;

pub(crate) const CHEVRON_DOWN_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#;
const CHEVRON_UP_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m18 15-6-6-6 6"/></svg>"#;
pub(crate) const FOLDER_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>"#;
pub(crate) const USAGE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 3v18h18"/><path d="M18 17V9"/><path d="M13 17V5"/><path d="M8 17v-3"/></svg>"#;
pub(crate) const SHIELD_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3 5 6v6c0 4.3 2.9 7.7 7 9 4.1-1.3 7-4.7 7-9V6z"/><path d="m9 12 2 2 4-4"/></svg>"#;

pub(crate) fn control_icon(markup: &'static str, size: f32) -> impl IntoElement {
    svg(ImageSrc::svg_markup(markup))
        .flex_none()
        .w(px(size))
        .h(px(size))
}

pub(crate) fn provider_icon_view(kind: ProviderKind, size: f32) -> impl IntoElement {
    svg(ImageSrc::svg_markup(provider_icon(kind)))
        .flex_none()
        .w(px(size))
        .h(px(size))
}

pub(crate) fn agent_icon_tile(kind: ProviderKind, size: f32) -> impl IntoElement {
    view()
        .flex_none()
        .w(px(size))
        .h(px(size))
        .rounded(px(size * 0.28))
        .bg(move || theme().muted.opacity(0.8))
        .items_center()
        .justify_center()
        .text_color(move || theme().foreground)
        .child(provider_icon_view(kind, size * 0.66))
}

/// A reusable option row for selects, popovers and menus. Selected and
/// pressable rows adapt their own visuals; the caller only supplies content
/// and state.
pub(crate) struct OptionRow {
    test_id: String,
    title: String,
    selected: Rc<dyn Fn() -> bool>,
    leading: Option<AnyElement>,
    description: Option<String>,
    badge: Option<(Option<String>, String)>,
    title_color: Option<Rc<dyn Fn() -> AdaptiveColor>>,
    on_press: Option<Rc<dyn Fn()>>,
}

impl OptionRow {
    pub(crate) fn new(test_id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            test_id: test_id.into(),
            title: title.into(),
            selected: Rc::new(|| false),
            leading: None,
            description: None,
            badge: None,
            title_color: None,
            on_press: None,
        }
    }

    pub(crate) fn selected(mut self, selected: impl Fn() -> bool + 'static) -> Self {
        self.selected = Rc::new(selected);
        self
    }

    pub(crate) fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading = Some(element.into_element());
        self
    }

    pub(crate) fn description(mut self, text: impl Into<String>) -> Self {
        self.description = Some(text.into());
        self
    }

    pub(crate) fn badge_with_test_id(
        mut self,
        test_id: impl Into<String>,
        text: impl Into<String>,
    ) -> Self {
        self.badge = Some((Some(test_id.into()), text.into()));
        self
    }

    pub(crate) fn title_color(mut self, color: impl Fn() -> AdaptiveColor + 'static) -> Self {
        self.title_color = Some(Rc::new(color));
        self
    }

    pub(crate) fn on_press(mut self, on_press: impl Fn() + 'static) -> Self {
        self.on_press = Some(Rc::new(on_press));
        self
    }

    pub(crate) fn into_element(self) -> AnyElement {
        let selected = self.selected;
        let selected_bg = selected.clone();
        let selected_check = selected.clone();
        let title = self.title;
        let title_color = self
            .title_color
            .unwrap_or_else(|| Rc::new(|| theme().foreground));
        let mut row = view()
            .test_id(&self.test_id)
            .w_full()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .px(px(8.0))
            .py(px(8.0))
            .rounded(px(8.0))
            .bg(move || {
                if selected_bg() {
                    theme().accent
                } else {
                    AdaptiveColor::TRANSPARENT
                }
            })
            .hover(move |s| s.bg(move || theme().foreground.opacity(0.06)))
            .transition_colors()
            .cursor_pointer();
        if let Some(on_press) = self.on_press {
            row = row.on_press(move || on_press());
        }
        if let Some(leading) = self.leading {
            row = row.child(leading);
        }
        let mut heading = view()
            .w_full()
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .child(
                text(move || title.clone())
                    .min_w(px(0.0))
                    .flex_shrink(1.0)
                    .text_size(px(13.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || title_color())
                    .truncate(),
            );
        if let Some((badge_test_id, badge_text)) = self.badge {
            let mut badge = view()
                .flex_none()
                .px(px(5.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(move || theme().foreground.opacity(0.06))
                .child(
                    text(move || badge_text.clone())
                        .text_size(px(10.5))
                        .text_color(move || theme().muted_foreground),
                );
            if let Some(test_id) = badge_test_id {
                badge = badge.test_id(&test_id);
            }
            heading = heading.child(badge);
        }
        let mut content = view()
            .flex_1()
            .min_w(px(0.0))
            .flex_col()
            .gap(px(1.0))
            .child(heading);
        if let Some(description) = self.description {
            content = content.child(
                text(move || description.clone())
                    .w_full()
                    .text_size(px(11.5))
                    .text_color(move || theme().muted_foreground),
            );
        }
        row = row.child(content);
        row.child(
            text(move || if selected_check() { "✓" } else { "" })
                .flex_none()
                .w(px(14.0))
                .text_size(px(12.5))
                .text_color(move || theme().primary),
        )
        .into_element()
    }
}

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
        .border_color(move || theme().border.opacity(0.45))
        .bg(move || theme().muted.opacity(0.55))
        .child(
            view()
                .absolute()
                .left(px(SEGMENT_PADDING))
                .top(px(SEGMENT_PADDING))
                .bottom(px(SEGMENT_PADDING))
                .w(move || px(segment_width()))
                .rounded(px(9.0))
                .border_1()
                .border_color(move || theme().border.opacity(0.7))
                .bg(move || theme().background.opacity(0.92))
                .opacity(move || {
                    if inner_width.get().0 > 0.0 {
                        1.0_f32
                    } else {
                        0.0_f32
                    }
                })
                .translate_x(move || px(offset()))
                .transition()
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
        .cursor_pointer();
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

pub(crate) fn switch_control(
    test_id: &str,
    checked: impl Fn() -> bool + 'static,
    on_change: impl Fn(&bool) + 'static,
    accessibility_label: impl Fn() -> Option<SharedString> + 'static,
) -> SwitchElement {
    switch()
        .test_id(test_id)
        .checked(checked)
        .on_change(on_change)
        .accessibility_label(accessibility_label)
        .cursor_pointer()
        .active(|s| s.opacity(0.75))
        .transition_opacity()
        .track_style(|s| {
            s.w(px(40.0))
                .h(px(22.0))
                .rounded(px(11.0))
                .p(px(2.0))
                .flex_row()
                .items_center()
                .bg(move || theme().muted)
                .transition_colors()
                .checked(|s| s.bg(move || theme().primary))
        })
        .thumb_style(|s| {
            s.w(px(18.0))
                .h(px(18.0))
                .rounded(px(9.0))
                .bg(AdaptiveColor::rgb(0xffffff, 0xffffff))
                .translate_x(px(0.0))
                .transition()
                .checked(|s| {
                    s.bg(move || theme().primary_foreground)
                        .translate_x(px(18.0))
                })
        })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CompactButtonTone {
    Outline,
    Ghost,
}

pub(crate) fn compact_button<T, U>(
    test_id: &str,
    label: T,
    tone: CompactButtonTone,
    on_press: U,
) -> impl IntoElement + use<T, U>
where
    T: Into<String>,
    U: Fn() + 'static,
{
    let label = label.into();
    let accessibility_label = label.clone();
    compact_button_with_label(test_id, label, accessibility_label, tone, on_press)
}

pub(crate) fn compact_button_with_label<T, U, V>(
    test_id: &str,
    label: T,
    accessibility_label: U,
    tone: CompactButtonTone,
    on_press: V,
) -> impl IntoElement + use<T, U, V>
where
    T: Into<String>,
    U: Into<String>,
    V: Fn() + 'static,
{
    let label = label.into();
    let accessibility_label = accessibility_label.into();
    let mut button = button()
        .test_id(test_id)
        .accessibility_label(move || Some(SharedString::from(accessibility_label.clone())))
        .h(px(32.0))
        .flex_row()
        .items_center()
        .justify_center()
        .rounded(px(8.0))
        .border_curve(BorderCurve::Continuous)
        .transition_colors()
        .active(|s| s.opacity(0.7))
        .cursor_pointer()
        .on_press(on_press);
    button = match tone {
        CompactButtonTone::Outline => button
            .px(px(10.0))
            .border_1()
            .border_color(move || theme().border.opacity(0.45))
            .bg(move || theme().background.opacity(0.55))
            .hover(|s| s.bg(move || theme().muted.opacity(0.55))),
        CompactButtonTone::Ghost => button
            .px(px(8.0))
            .hover(|s| s.bg(move || theme().foreground.opacity(0.06))),
    };
    button.child(
        text(move || label.clone())
            .text_size(px(11.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(move || match tone {
                CompactButtonTone::Outline => theme().foreground,
                CompactButtonTone::Ghost => theme().muted_foreground,
            }),
    )
}

pub(crate) fn icon_button<L, P, C>(
    test_id: &str,
    accessibility_label: L,
    size: f32,
    on_press: P,
    content: C,
) -> impl IntoElement + use<L, P, C>
where
    L: Fn() -> String + 'static,
    P: Fn() + 'static,
    C: IntoElement,
{
    icon_button_with_disabled(
        test_id,
        accessibility_label,
        size,
        || false,
        on_press,
        content,
    )
}

pub(crate) fn icon_button_with_disabled<L, D, P, C>(
    test_id: &str,
    accessibility_label: L,
    size: f32,
    disabled: D,
    on_press: P,
    content: C,
) -> impl IntoElement + use<L, D, P, C>
where
    L: Fn() -> String + 'static,
    D: Fn() -> bool + Copy + 'static,
    P: Fn() + 'static,
    C: IntoElement,
{
    button()
        .test_id(test_id)
        .accessibility_label(move || Some(SharedString::from(accessibility_label())))
        .disabled(disabled)
        .w(px(size))
        .h(px(size))
        .rounded(px(size * 0.3))
        .border_curve(BorderCurve::Continuous)
        .items_center()
        .justify_center()
        .hover(move |s| {
            s.bg(move || {
                if disabled() {
                    AdaptiveColor::TRANSPARENT
                } else {
                    theme().foreground.opacity(0.08)
                }
            })
        })
        .transition_colors()
        .active(|s| s.opacity(0.6))
        .cursor_pointer()
        .opacity(move || if disabled() { 0.38_f32 } else { 1.0_f32 })
        .on_press(on_press)
        .text_color(move || theme().muted_foreground)
        .child(content)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PillButtonTone {
    Primary,
    Secondary,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PillButtonSize {
    Regular,
    Small,
    Compact,
}

pub(crate) fn pill_button<T, U, V>(
    test_id: Option<&str>,
    label: T,
    accessibility_label: U,
    tone: PillButtonTone,
    size: PillButtonSize,
    on_press: V,
) -> impl IntoElement + use<T, U, V>
where
    T: Fn() -> String + Copy + 'static,
    U: Fn() -> String + Copy + 'static,
    V: Fn() + 'static,
{
    let (height, padding_x, font_weight, font_size) = match size {
        PillButtonSize::Regular => (36.0, 18.0, FontWeight::SEMIBOLD, 13.0),
        PillButtonSize::Small => (34.0, 16.0, FontWeight::MEDIUM, 13.0),
        PillButtonSize::Compact => (28.0, 12.0, FontWeight::MEDIUM, 12.0),
    };
    let mut element = button()
        .accessibility_label(move || Some(SharedString::from(accessibility_label())))
        .px(px(padding_x))
        .h(px(height))
        .rounded_full()
        .border_curve(BorderCurve::Circular)
        .items_center()
        .justify_center()
        .bg(move || match tone {
            PillButtonTone::Primary => theme().primary,
            PillButtonTone::Secondary => theme().foreground.opacity(0.06),
        })
        .hover(move |s| match tone {
            PillButtonTone::Primary => s.opacity(0.88),
            PillButtonTone::Secondary => s.bg(move || theme().foreground.opacity(0.10)),
        })
        .active(|s| s.opacity(0.72))
        .transition_colors()
        .cursor_pointer()
        .on_press(on_press)
        .child(
            text(label)
                .text_size(px(font_size))
                .font_weight(font_weight)
                .text_color(move || match tone {
                    PillButtonTone::Primary => theme().primary_foreground,
                    PillButtonTone::Secondary => theme().foreground,
                }),
        );
    if let Some(test_id) = test_id {
        element = element.test_id(test_id);
    }
    element
}

pub(crate) fn primary_button(
    label_en: &'static str,
    label_zh: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    primary_button_with_label(label_en, label_zh, label_en, label_zh, on_press)
}

pub(crate) fn primary_button_with_label(
    label_en: &'static str,
    label_zh: &'static str,
    accessibility_en: &'static str,
    accessibility_zh: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let label = move || tr(label_en, label_zh);
    let accessibility = move || tr(accessibility_en, accessibility_zh);
    pill_button(
        None,
        label,
        accessibility,
        PillButtonTone::Primary,
        PillButtonSize::Regular,
        on_press,
    )
}

pub(crate) fn ghost_button(
    label_en: &'static str,
    label_zh: &'static str,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    let label = move || tr(label_en, label_zh);
    pill_button(
        None,
        label,
        label,
        PillButtonTone::Secondary,
        PillButtonSize::Regular,
        on_press,
    )
}

pub(crate) fn panel_button<T>(
    label_en: &'static str,
    label_zh: &'static str,
    test_id: &str,
    primary: bool,
    on_press: T,
) -> impl IntoElement + use<T>
where
    T: Fn() + 'static,
{
    panel_pill_button(
        label_en,
        label_zh,
        test_id,
        primary,
        PillButtonSize::Small,
        on_press,
    )
}

pub(crate) fn panel_compact_button<T>(
    label_en: &'static str,
    label_zh: &'static str,
    test_id: &str,
    primary: bool,
    on_press: T,
) -> impl IntoElement + use<T>
where
    T: Fn() + 'static,
{
    panel_pill_button(
        label_en,
        label_zh,
        test_id,
        primary,
        PillButtonSize::Compact,
        on_press,
    )
}

fn panel_pill_button<T>(
    label_en: &'static str,
    label_zh: &'static str,
    test_id: &str,
    primary: bool,
    size: PillButtonSize,
    on_press: T,
) -> impl IntoElement + use<T>
where
    T: Fn() + 'static,
{
    let label = move || tr(label_en, label_zh);
    pill_button(
        Some(test_id),
        label,
        label,
        if primary {
            PillButtonTone::Primary
        } else {
            PillButtonTone::Secondary
        },
        size,
        on_press,
    )
}
