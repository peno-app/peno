//! Settings panel: preferences, locally detected agents and mobile diagnostics.

mod about;
mod advanced;
mod agents;
mod appearance;
mod general;
mod mobile_test;
mod qr;
mod share;
pub(crate) use share::Share;

use about::about_tab;
use advanced::advanced_tab;
use agents::agents_tab;
use appearance::appearance_tab;
use general::general_tab;

use super::labels::effort_label;

use nsh_base::theme;
use nsh_base::{SelectEntry, SelectItem, tab, tabs};
use nsh_core::element::desktop::title_bar;
use nsh_core::element::{ImageSrc, input, svg};
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use crate::agent::events::ModelInfo;
use crate::agent::provider::ProviderKind;
use crate::i18n::{LanguagePreference, tr};
use crate::state::{AgentStatus, SettingsTab, Store, ThemePreference};

pub(super) use super::controls::{
    Button, ButtonTone, ControlSize, IconButton, OptionRow, QUEUE_ICON, STEER_ICON,
    SegmentedOption, SelectSize, SelectTriggerTone, agent_icon_tile, app_select, segmented_control,
    select_trigger, switch_control,
};

const SLIDERS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="21" x2="14" y1="4" y2="4"/><line x1="10" x2="3" y1="4" y2="4"/><line x1="21" x2="12" y1="12" y2="12"/><line x1="8" x2="3" y1="12" y2="12"/><line x1="21" x2="16" y1="20" y2="20"/><line x1="12" x2="3" y1="20" y2="20"/><line x1="14" x2="14" y1="2" y2="6"/><line x1="8" x2="8" y1="10" y2="14"/><line x1="16" x2="16" y1="18" y2="22"/></svg>"#;
const SUN_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.93 4.93 1.41 1.41"/><path d="m17.66 17.66 1.41 1.41"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m6.34 17.66-1.41 1.41"/><path d="m19.07 4.93-1.41 1.41"/></svg>"#;
const MONITOR_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="20" height="14" x="2" y="3" rx="2"/><line x1="8" x2="16" y1="21" y2="21"/><line x1="12" x2="12" y1="17" y2="21"/></svg>"#;
const MOON_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/></svg>"#;
const TERMINAL_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="4 17 10 11 4 5"/><line x1="12" x2="20" y1="19" y2="19"/></svg>"#;
const ADVANCED_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></svg>"#;
const INFO_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/></svg>"#;

fn icon(markup: &str) -> impl IntoElement {
    svg(ImageSrc::svg_markup(markup))
        .flex_none()
        .w(px(14.0))
        .h(px(14.0))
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
                        .h(px(56.0))
                        .px(px(28.0))
                        .flex_row()
                        .items_center()
                        .bg(move || theme().card)
                        .border_b_1()
                        .border_b_color(move || theme().border)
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
                            ))
                            .child(when(
                                move || tab.get() == SettingsTab::Advanced,
                                move || advanced_tab(store),
                            ))
                            .child(when(
                                move || tab.get() == SettingsTab::About,
                                move || about_tab(store),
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
        SettingsTab::MobileTest => tr("Remote connection", "远程连接"),
        SettingsTab::Advanced => tr("Advanced", "高级"),
        SettingsTab::About => tr("About", "关于"),
    }
}

fn settings_nav(tab: Signal<SettingsTab>) -> impl IntoElement {
    view()
        .w(px(228.0))
        .flex_none()
        .h_full()
        .flex_col()
        .bg(move || super::theme::settings_nav_bg())
        .border_r_1()
        .border_r_color(move || theme().border)
        .child(
            view()
                .flex_none()
                .h(px(56.0))
                .pl(move || title_bar().left + px(12.0))
                .pr(px(16.0))
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .window_drag(true)
                .child(
                    text(move || tr("Settings", "设置"))
                        .role(AccessibilityRole::Header)
                        .accessibility_level(2)
                        .text_size(px(15.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground)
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
                .child(nav_item(
                    tab,
                    SettingsTab::General,
                    "General",
                    "通用",
                    "settings-nav-general",
                    SLIDERS_ICON,
                ))
                .child(nav_item(
                    tab,
                    SettingsTab::Appearance,
                    "Appearance",
                    "外观",
                    "settings-nav-appearance",
                    SUN_ICON,
                ))
                .child(nav_item(
                    tab,
                    SettingsTab::Agents,
                    "Agents",
                    "智能体",
                    "settings-nav-agents",
                    TERMINAL_ICON,
                ))
                .child(nav_item(
                    tab,
                    SettingsTab::MobileTest,
                    "Remote connection",
                    "远程连接",
                    "settings-nav-mobile",
                    MONITOR_ICON,
                ))
                .child(nav_item(
                    tab,
                    SettingsTab::Advanced,
                    "Advanced",
                    "高级",
                    "settings-nav-advanced",
                    ADVANCED_ICON,
                ))
                .child(nav_item(
                    tab,
                    SettingsTab::About,
                    "About",
                    "关于",
                    "settings-nav-about",
                    INFO_ICON,
                )),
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
        .rounded(px(9.0))
        .border_curve(BorderCurve::Continuous)
        .bg(move || {
            if selected() {
                super::theme::nav_selected_bg()
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if selected() {
                    super::theme::nav_selected_bg()
                } else {
                    theme().foreground.opacity(0.05)
                }
            })
        })
        .transition_colors()
        .cursor_pointer()
        .active(|s| s.opacity(0.7))
        .child(when(selected, move || {
            view()
                .w(px(3.0))
                .h(px(14.0))
                .rounded(px(1.5))
                .bg(move || super::theme::brand_accent())
                .into_element()
        }))
        .child(
            view()
                .text_color(move || {
                    if selected() {
                        super::theme::accent_ink()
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
                        super::theme::accent_ink()
                    } else {
                        theme().foreground.opacity(0.88)
                    }
                }),
        )
}

fn section_description(
    description_en: &'static str,
    description_zh: &'static str,
) -> impl IntoElement {
    text(move || tr(description_en, description_zh))
        .text_size(px(13.0))
        .text_color(move || theme().muted_foreground)
}

fn settings_card(content: impl IntoElement) -> impl IntoElement {
    view()
        .w_full()
        .rounded(px(14.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .overflow_hidden()
        .child(content)
}

const DEFAULT_MODEL_VALUE: &str = "__default__";
const LOADING_MODEL_VALUE: &str = "__loading__";

// --- Agents -----------------------------------------------------------------
