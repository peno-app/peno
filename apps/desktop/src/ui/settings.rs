//! Settings panel: preferences, locally detected agents and mobile diagnostics.

mod agents;
mod appearance;
mod general;
mod mobile_test;
mod qr;
mod share;
pub(crate) use share::Share;

use agents::agents_tab;
use appearance::appearance_tab;
use general::general_tab;

use super::labels::effort_label;

use std::rc::Rc;

use nsh_base::theme;
use nsh_base::button;
use nsh_base::{
    SelectEntry, SelectEvent, SelectItem, SwitchElement, radio, radio_group, select, switch, tab, tabs,
};
use nsh_core::geometry::Axis;
use nsh_core::element::desktop::title_bar;
use nsh_core::element::{ImageSrc, input, svg};
use nsh_core::prelude::*;
use nsh_core::GlassEffect;

use crate::agent::events::ModelInfo;
use crate::agent::icons::provider_icon;
use crate::agent::provider::ProviderKind;
use crate::i18n::{LanguagePreference, tr};
use crate::state::{AgentStatus, SettingsTab, Store, ThemePreference};

const SLIDERS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="21" x2="14" y1="4" y2="4"/><line x1="10" x2="3" y1="4" y2="4"/><line x1="21" x2="12" y1="12" y2="12"/><line x1="8" x2="3" y1="12" y2="12"/><line x1="21" x2="16" y1="20" y2="20"/><line x1="12" x2="3" y1="20" y2="20"/><line x1="14" x2="14" y1="2" y2="6"/><line x1="8" x2="8" y1="10" y2="14"/><line x1="16" x2="16" y1="18" y2="22"/></svg>"#;
const SUN_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.93 4.93 1.41 1.41"/><path d="m17.66 17.66 1.41 1.41"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m6.34 17.66-1.41 1.41"/><path d="m19.07 4.93-1.41 1.41"/></svg>"#;
const MONITOR_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="20" height="14" x="2" y="3" rx="2"/><line x1="8" x2="16" y1="21" y2="21"/><line x1="12" x2="12" y1="17" y2="21"/></svg>"#;
const MOON_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/></svg>"#;
const TERMINAL_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="4 17 10 11 4 5"/><line x1="12" x2="20" y1="19" y2="19"/></svg>"#;

pub(super) struct SegmentedOption<T> {
    pub value: T,
    pub test_id: &'static str,
    pub label_en: &'static str,
    pub label_zh: &'static str,
    pub icon: Option<&'static str>,
}

const SEGMENT_GAP: f32 = 3.0;
const SEGMENT_PADDING: f32 = 4.0;

pub(super) fn settings_segmented<T: Copy + PartialEq + 'static>(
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
                .opacity(move || if inner_width.get().0 > 0.0 { 1.0_f32 } else { 0.0_f32 })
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
                    let selected = selected;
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
        .checked(move || selected())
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
                .child(icon(markup)),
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

fn icon(markup: &str) -> impl IntoElement {
    svg(ImageSrc::svg_markup(markup)).flex_none().w(px(14.0)).h(px(14.0))
}

pub(super) fn settings_switch(
    test_id: &'static str,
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

pub(super) fn panel_button(
    label_en: &'static str,
    label_zh: &'static str,
    test_id: &'static str,
    primary: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .test_id(test_id)
        .accessibility_label(move || Some(SharedString::from(tr(label_en, label_zh))))
        .px(px(16.0))
        .h(px(34.0))
        .rounded_full()
        .border_curve(BorderCurve::Circular)
        .backdrop_blur(px(20.0))
        .backdrop_saturate(1.4)
        .glass_effect(GlassEffect::Regular.interactive())
        .glass_tint_color(move || {
            Some(if primary {
                theme().primary.opacity(0.78)
            } else {
                theme().foreground.opacity(0.06)
            })
        })
        .bg(AdaptiveColor::TRANSPARENT)
        .items_center()
        .justify_center()
        .hover(|s| s.opacity(0.88))
        .transition_colors()
        .active(|s| s.opacity(0.7))
        .cursor_pointer()
        .on_press(move || on_press())
        .child(
            text(move || tr(label_en, label_zh))
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || {
                    if primary {
                        theme().primary_foreground
                    } else {
                        theme().foreground
                    }
                }),
        )
}

pub(super) fn settings_panel(store: Store, share: Share) -> impl IntoElement {
    let agents = store.agents_signal();
    let tab = store.settings_tab_signal();
    view()
        .flex_1()
        .w_full()
        .h_full()
        .min_w(px(0.0))
        .flex_row()
        .child(settings_nav(tab))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .flex_col()
                .bg(move || theme().background)
                .child(
                    view()
                        .w_full()
                        .flex_none()
                        .h(px(48.0))
                        .px(px(28.0))
                        .flex_row()
                        .items_center()
                        .window_drag(true)
                        .child(
                            text(move || settings_tab_title(tab.get()))
                                .role(AccessibilityRole::Header)
                                .accessibility_level(1)
                                .text_size(px(16.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        ),
                )
                .child(
                    scroll().flex_1().w_full().child(
                        view()
                            .w_full()
                            .max_w(px(780.0))
                            .px(px(28.0))
                            .py(px(22.0))
                            .flex_col()
                            .gap(px(20.0))
                            .child(when(
                                move || tab.get() == SettingsTab::General,
                                move || general_tab(store),
                            ))
                            .child(when(
                                move || tab.get() == SettingsTab::Appearance,
                                move || appearance_tab(store),
                            ))
                            .child(when(
                                move || tab.get() == SettingsTab::Agents,
                                move || agents_tab(store, agents),
                            ))
                            .child(when(
                                move || tab.get() == SettingsTab::MobileTest,
                                move || mobile_test::panel(store, share),
                            )),
                    ),
                ),
        )
}

fn settings_tab_title(tab: SettingsTab) -> String {
    match tab {
        SettingsTab::General => tr("General", "通用"),
        SettingsTab::Appearance => tr("Appearance", "外观"),
        SettingsTab::Agents => tr("Agents", "智能体"),
        SettingsTab::MobileTest => tr("Mobile test", "手机联测"),
    }
}

fn settings_nav(tab: Signal<SettingsTab>) -> impl IntoElement {
    view()
        .w(px(228.0))
        .flex_none()
        .h_full()
        .flex_col()
        .bg(move || theme().sidebar.opacity(0.55))
        .child(
            view()
                .flex_none()
                .h(px(48.0))
                .pl(move || title_bar().left + px(10.0))
                .pr(px(12.0))
                .flex_row()
                .items_center()
                .window_drag(true)
                .child(
                    text(move || tr("Settings", "设置"))
                        .role(AccessibilityRole::Header)
                        .accessibility_level(2)
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().sidebar_foreground)
                        .truncate(),
                ),
        )
        .child(
            tabs()
                .orientation(Axis::Vertical)
                .w_full()
                .flex_1()
                .px(px(10.0))
                .pt(px(4.0))
                .pb(px(10.0))
                .flex_col()
                .gap(px(3.0))
                .child(nav_item(tab, SettingsTab::General, "General", "通用", "settings-nav-general", SLIDERS_ICON))
                .child(nav_item(tab, SettingsTab::Appearance, "Appearance", "外观", "settings-nav-appearance", SUN_ICON))
                .child(nav_item(tab, SettingsTab::Agents, "Agents", "智能体", "settings-nav-agents", TERMINAL_ICON))
                .child(nav_item(tab, SettingsTab::MobileTest, "Mobile test", "手机联测", "settings-nav-mobile", MONITOR_ICON)),
        )
}

fn nav_item(
    active: Signal<SettingsTab>,
    target: SettingsTab,
    label_en: &'static str,
    label_zh: &'static str,
    test_id: &'static str,
    icon_markup: &'static str,
) -> impl IntoElement {
    let selected = move || active.get() == target;
    tab()
        .test_id(test_id)
        .selected(move || active.get() == target)
        .on_press(move |_: &()| active.set(target))
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .px(px(12.0))
        .py(px(9.0))
        .rounded(px(10.0))
        .border_curve(BorderCurve::Continuous)
        .bg(move || {
            if selected() {
                theme().sidebar_foreground.opacity(0.09)
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.bg(move || theme().sidebar_foreground.opacity(0.05)))
        .transition_colors()
        .cursor_pointer()
        .active(|s| s.opacity(0.6))
        .child(
            view()
                .text_color(move || {
                    if selected() {
                        theme().sidebar_foreground
                    } else {
                        theme().muted_foreground
                    }
                })
                .child(icon(icon_markup)),
        )
        .child(
            text(move || tr(label_en, label_zh))
                .text_size(px(13.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || {
                    if selected() {
                        theme().sidebar_foreground
                    } else {
                        theme().muted_foreground
                    }
                }),
        )
}

fn section_description(description_en: &'static str, description_zh: &'static str) -> impl IntoElement {
    text(move || tr(description_en, description_zh))
        .text_size(px(13.0))
        .text_color(move || theme().muted_foreground)
}

fn settings_card(content: impl IntoElement) -> impl IntoElement {
    view()
        .w_full()
        .rounded(px(18.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.45))
        .bg(move || theme().card.opacity(0.82))
        .overflow_hidden()
        .child(content)
}

const DEFAULT_MODEL_VALUE: &str = "__default__";
const LOADING_MODEL_VALUE: &str = "__loading__";

fn agent_icon_tile(kind: ProviderKind, size: f32) -> impl IntoElement {    view()
        .flex_none()
        .w(px(size))
        .h(px(size))
        .rounded(px(size * 0.28))
        .bg(move || theme().muted.opacity(0.8))
        .items_center()
        .justify_center()
        .text_color(move || theme().foreground)
        .child(
            svg(ImageSrc::svg_markup(provider_icon(kind)))
                .flex_none()
                .w(px(size * 0.66))
                .h(px(size * 0.66)),
        )
}

// --- Agents -----------------------------------------------------------------
