//! The secondary preferences window. The sidebar and form header stay put; only
//! the active pane owns scrollable content, local drafts and transient dialogs.

mod about;
mod advanced;
mod agents;
mod appearance;
mod general;
mod mobile_test;
mod qr;
mod share;
pub(crate) use share::Share;

use nsh_base::{SelectEntry, SelectItem, tab, tabs, theme};
use nsh_core::element::desktop::title_bar;
use nsh_core::element::{Input, input};
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use super::controls::{
    Button, ButtonTone, ControlSize, FIELD_HEIGHT, FIELD_RADIUS, IconButton, OptionRow, SelectSize,
    SelectTriggerTone, agent_icon_tile, app_select, control_icon, feedback_ms, provider_icon_view,
    select_trigger, switch_control,
};
use super::labels::effort_label;
use super::theme as palette;
use crate::agent::events::ModelInfo;
use crate::agent::provider::ProviderKind;
use crate::i18n::{LanguagePreference, tr};
use crate::state::{AgentStatus, SettingsTab, Store, ThemePreference};

const SIDEBAR_WIDTH: f32 = 216.0;
const FORM_WIDTH: f32 = 596.0;
const FORM_GUTTER: f32 = 24.0;
const CARD_RADIUS: f32 = 16.0;

const SETTINGS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m9.5 3 .7-1h3.6l.7 2 2 .9 2-.7 2.2 2.3-.6 2 1 2 1 .4v3.2l-1.8.7-.9 2 .5 2-2.4 2-2-.7-2 .9-.5 1H10l-.7-1.7-2-.9-2 .5-2.1-2.3.6-2-.9-2-1-.5V10l1.9-.8.9-1.9-.5-2 2.4-2 2 .6Z M15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0"/></svg>"#;
const SUN_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M4.9 4.9l1.4 1.4m11.4 11.4 1.4 1.4M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/></svg>"#;
const TERMINAL_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m4 5 7 7-7 7m9 0h7"/></svg>"#;
const PHONE_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><rect width="14" height="20" x="5" y="2" rx="3"/><path d="M11 18h2"/></svg>"#;
const SLIDERS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M3 4h7m4 0h7M3 12h5m4 0h9M3 20h9m4 0h5M14 2v4m-6 4v4m8 4v4"/></svg>"#;
const INFO_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="12" cy="12" r="10"/><path d="M12 16v-4m0-4h.01"/></svg>"#;
use super::controls::{CHECK_ICON, CLOSE_ICON};

pub(super) fn settings_panel(store: Store, share: Share) -> impl IntoElement {
    let active = store.settings_tab_signal();
    let body = element_ref();
    effect(move || {
        let _ = active.get();
        body.scroll_to(Point::default(), false);
    });
    view()
        .flex_1()
        .w_full()
        .h_full()
        .min_w_0()
        .flex_row()
        .bg(move || theme().background)
        .child(settings_nav(active))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .child(
                    view()
                        .flex_none()
                        .items_center()
                        .px(px(FORM_GUTTER))
                        .window_drag(true)
                        .child(
                            form_column()
                                .test_id("settings-header")
                                .min_h(px(86.0))
                                .pt_3()
                                .pr(move || title_bar().right)
                                .flex_row()
                                .items_center()
                                .gap_3()
                                .border_b_1()
                                .border_b_color(move || theme().border)
                                .child(
                                    text(move || settings_tab_title(active.get()))
                                        .role(AccessibilityRole::Header)
                                        .accessibility_level(1)
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(23.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(move || theme().foreground),
                                )
                                .child(
                                    view().window_drag(false).child(
                                        IconButton::new(
                                            "settings-close",
                                            move || tr("Close settings", "关闭设置"),
                                            control_icon(CLOSE_ICON, 18.0),
                                        )
                                        .size(ControlSize::Lg)
                                        .on_press(move || store.close_settings())
                                        .into_element(),
                                    ),
                                ),
                        ),
                )
                .child(
                    scroll()
                        .test_id("settings-scroll")
                        .element_ref(&body)
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .child(
                            view()
                                .w_full()
                                .items_center()
                                .px(px(FORM_GUTTER))
                                .pb_8()
                                .child(form_column().test_id("settings-form").child(dynamic(
                                    move || {
                                        let tab = active.get();
                                        untracked(|| match tab {
                                            SettingsTab::General => {
                                                general::general_tab(store).into_element()
                                            }
                                            SettingsTab::Appearance => {
                                                appearance::appearance_tab(store).into_element()
                                            }
                                            SettingsTab::Agents => {
                                                agents::agents_tab(store).into_element()
                                            }
                                            SettingsTab::MobileTest => {
                                                mobile_test::panel(store, share).into_element()
                                            }
                                            SettingsTab::Advanced => {
                                                advanced::advanced_tab(store).into_element()
                                            }
                                            SettingsTab::About => {
                                                about::about_tab(store).into_element()
                                            }
                                        })
                                    },
                                ))),
                        ),
                ),
        )
}

fn form_column() -> View {
    view().w_full().max_w(px(FORM_WIDTH)).min_w_0()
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

fn settings_nav(active: Signal<SettingsTab>) -> impl IntoElement {
    let destinations = [
        (SettingsTab::General, "settings-nav-general", SETTINGS_ICON),
        (SettingsTab::Appearance, "settings-nav-appearance", SUN_ICON),
        (SettingsTab::Agents, "settings-nav-agents", TERMINAL_ICON),
        (SettingsTab::MobileTest, "settings-nav-mobile", PHONE_ICON),
        (SettingsTab::Advanced, "settings-nav-advanced", SLIDERS_ICON),
        (SettingsTab::About, "settings-nav-about", INFO_ICON),
    ];
    view()
        .test_id("settings-nav")
        .w(px(SIDEBAR_WIDTH))
        .h_full()
        .flex_col()
        .flex_none()
        .bg(palette::settings_nav_bg)
        .border_r_1()
        .border_r_color(move || theme().border)
        .child(
            view()
                .flex_none()
                .min_h(px(122.0))
                .pt(move || px(title_bar().top.0.max(50.0)))
                .pl(px(22.0))
                .justify_center()
                .window_drag(true)
                .child(
                    text(move || tr("Settings", "设置"))
                        .role(AccessibilityRole::Header)
                        .accessibility_level(1)
                        .text_size(px(22.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                ),
        )
        .child(
            scroll().px_3().flex_1().min_h_0().w_full().child(
                tabs()
                    .w_full()
                    .orientation(Axis::Vertical)
                    .accessibility_label(move || Some(tr("Settings", "设置").into()))
                    .flex_col()
                    .gap_2()
                    .indicator_style(|s| {
                        s.left_0()
                            .right_0()
                            .rounded(px(11.0))
                            .bg(palette::nav_selected_bg)
                    })
                    .children(
                        destinations
                            .into_iter()
                            .map(|(target, test_id, icon)| nav_item(active, target, test_id, icon)),
                    ),
            ),
        )
        .child(
            view()
                .test_id("settings-brand")
                .flex_none()
                .flex_row()
                .items_center()
                .gap(px(9.0))
                .pl(px(19.0))
                .pb(px(21.0))
                .child(image(asset!("logo.png")).size_8())
                .child(
                    text("Peno")
                        .text_size(px(17.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                ),
        )
}

fn nav_item(
    active: Signal<SettingsTab>,
    target: SettingsTab,
    test_id: &'static str,
    icon: &'static str,
) -> impl IntoElement {
    let selected = move || active.get() == target;
    tab()
        .test_id(test_id)
        .selected(selected)
        .accessibility_label(move || Some(settings_tab_title(target).into()))
        .on_press(move |_: &()| active.set(target))
        .w_full()
        .min_h_10()
        .flex_row()
        .items_center()
        .gap(px(9.0))
        .px_3()
        .rounded(px(11.0))
        .text_color(move || {
            if selected() {
                theme().foreground
            } else {
                theme().muted_foreground
            }
        })
        .hover(|s| s.bg(move || theme().foreground.opacity(0.05)))
        .active(|s| s.bg(move || theme().foreground.opacity(0.10)))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .transition_colors()
        .duration(feedback_ms)
        .child(control_icon(icon, 18.0))
        .child(
            text(move || settings_tab_title(target))
                .flex_1()
                .min_w_0()
                .text_sm()
                .font_weight(FontWeight::MEDIUM),
        )
}

fn section_title(en: &'static str, zh: &'static str) -> impl IntoElement {
    text(move || tr(en, zh))
        .role(AccessibilityRole::Header)
        .accessibility_level(2)
        .text_base()
        .line_height(px(22.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(move || theme().foreground)
}

fn section_description(en: &'static str, zh: &'static str) -> impl IntoElement {
    text(move || tr(en, zh))
        .text_sm()
        .line_height(px(21.0))
        .text_color(move || theme().muted_foreground)
}

fn settings_card(content: impl IntoElement) -> impl IntoElement {
    view()
        .w_full()
        .rounded(px(CARD_RADIUS))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border)
        .bg(palette::surface_subtle)
        .child(content)
}

fn field_label(en: &'static str, zh: &'static str) -> impl IntoElement {
    text(move || tr(en, zh))
        .text_sm()
        .line_height(px(20.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(move || theme().foreground)
}

// The settings action variant adds an optional leading glyph and a stable lane
// for labels that change while a request is in progress.
fn action_button(
    test_id: &str,
    label: impl Fn() -> String + Copy + 'static,
    icon: &'static str,
    width: f32,
    primary: bool,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    nsh_base::button()
        .test_id(test_id)
        .accessibility_label(move || Some(label().into()))
        .on_press(on_press)
        .flex_none()
        .min_w(px(width))
        .min_h(px(34.0))
        .px_3()
        .flex_row()
        .gap(px(7.0))
        .items_center()
        .justify_center()
        .rounded(px(FIELD_RADIUS))
        .border_1()
        .border_color(move || {
            if primary {
                theme().primary
            } else {
                theme().input
            }
        })
        .bg(move || {
            if primary {
                theme().primary
            } else {
                theme().card
            }
        })
        .text_color(move || {
            if primary {
                theme().primary_foreground
            } else {
                theme().foreground
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if primary {
                    theme().primary.opacity(0.9)
                } else {
                    theme().muted
                }
            })
        })
        .active(|s| {
            s.opacity(0.75)
                .scale(move || if reduce_motion() { 1.0_f32 } else { 0.97_f32 })
        })
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
        .disabled_style(|s| s.opacity(0.5))
        .transition()
        .duration(feedback_ms)
        .when(!icon.is_empty(), |v| v.child(control_icon(icon, 16.0)))
        .child(
            text(label)
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM),
        )
}

fn settings_input(test_id: &str, label: impl Fn() -> String + 'static) -> Input {
    input()
        .test_id(test_id)
        .accessible(true)
        .role(AccessibilityRole::Textbox)
        .label(label)
        .auto_correct(false)
        .auto_capitalize(AutoCapitalize::None)
        .text_size(px(13.0))
        .text_color(move || theme().foreground)
        .placeholder_color(move || nsh_core::element::color(theme().muted_foreground))
        .w_full()
        .min_w_0()
        .h(px(FIELD_HEIGHT))
        .px_3()
        .rounded(px(FIELD_RADIUS))
        .bg(move || theme().card)
        .border_1()
        .border_color(move || theme().input)
        .focus(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
}
