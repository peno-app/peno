//! Settings panel: General, Appearance and locally detected agents.

use nsh_base::theme;
use nsh_core::element::{ImageSrc, svg};
use nsh_core::prelude::*;
use nsh_core::{Checked, GlassEffect};

use crate::agent::icons::provider_icon;
use crate::agent::provider::ProviderKind;
use crate::i18n::{LanguagePreference, tr};
use crate::state::{AgentStatus, Store, ThemePreference};

const SLIDERS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="21" x2="14" y1="4" y2="4"/><line x1="10" x2="3" y1="4" y2="4"/><line x1="21" x2="12" y1="12" y2="12"/><line x1="8" x2="3" y1="12" y2="12"/><line x1="21" x2="16" y1="20" y2="20"/><line x1="12" x2="3" y1="20" y2="20"/><line x1="14" x2="14" y1="2" y2="6"/><line x1="8" x2="8" y1="10" y2="14"/><line x1="16" x2="16" y1="18" y2="22"/></svg>"#;
const SUN_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.93 4.93 1.41 1.41"/><path d="m17.66 17.66 1.41 1.41"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m6.34 17.66-1.41 1.41"/><path d="m19.07 4.93-1.41 1.41"/></svg>"#;
const MONITOR_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="20" height="14" x="2" y="3" rx="2"/><line x1="8" x2="16" y1="21" y2="21"/><line x1="12" x2="12" y1="17" y2="21"/></svg>"#;
const MOON_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/></svg>"#;
const TERMINAL_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="4 17 10 11 4 5"/><line x1="12" x2="20" y1="19" y2="19"/></svg>"#;

fn icon(markup: &str) -> impl IntoElement {
    svg(ImageSrc::svg_markup(markup)).flex_none().w(px(14.0)).h(px(14.0))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    General,
    Appearance,
    Agents,
}

pub fn settings_panel(store: Store) -> impl IntoElement {
    let agents = store.agents_signal();
    let tab = signal(SettingsTab::General);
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
                        .px(px(20.0))
                        .flex_row()
                        .items_center()
                        .gap(px(12.0))
                        .window_drag(true)
                        .child(
                            view()
                                .test_id("settings-close")
                                .accessible(true)
                                .role(AccessibilityRole::Button)
                                .label(move || tr("Done", "完成"))
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .px(px(14.0))
                                .h(px(34.0))
                                .rounded_full()
                                .border_curve(BorderCurve::Circular)
                                .backdrop_blur(px(20.0))
                                .backdrop_saturate(1.4)
                                .glass_effect(GlassEffect::Regular.interactive())
                                .glass_tint_color(move || Some(theme().foreground.opacity(0.06)))
                                .bg(AdaptiveColor::TRANSPARENT)
                                .active(|s| s.opacity(0.75))
                                .cursor_pointer()
                                .on_press(move || store.close_settings())
                                .child(
                                    text("✓")
                                        .text_size(px(13.0))
                                        .text_color(move || theme().muted_foreground),
                                )
                                .child(
                                    text(move || tr("Done", "完成"))
                                        .text_size(px(13.0))
                                        .text_color(move || theme().foreground),
                                ),
                        )
                        .child(
                            text(move || tr("Settings", "设置"))
                                .role(AccessibilityRole::Header)
                                .accessibility_level(1)
                                .text_size(px(15.5))
                                .font_weight(FontWeight::SEMIBOLD),
                        ),
                )
                .child(
                    scroll().flex_1().w_full().child(
                        view()
                            .w_full()
                            .max_w(px(780.0))
                            .px(px(36.0))
                            .py(px(28.0))
                            .flex_col()
                            .gap(px(22.0))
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
                            )),
                    ),
                ),
        )
}

fn settings_nav(tab: Signal<SettingsTab>) -> impl IntoElement {
    view()
        .w(px(228.0))
        .flex_none()
        .h_full()
        .flex_col()
        .bg(move || theme().sidebar)
        .border_r_1()
        .border_r_color(move || theme().sidebar_border.opacity(0.55))
        .child(
            view()
                .w_full()
                .flex_1()
                .px(px(12.0))
                .pt(px(12.0))
                .pb(px(10.0))
                .flex_col()
                .gap(px(4.0))
                .child(nav_item(tab, SettingsTab::General, "General", "通用", "settings-nav-general", SLIDERS_ICON))
                .child(nav_item(tab, SettingsTab::Appearance, "Appearance", "外观", "settings-nav-appearance", SUN_ICON))
                .child(nav_item(tab, SettingsTab::Agents, "Agents", "智能体", "settings-nav-agents", TERMINAL_ICON)),
        )
}

fn nav_item(
    tab: Signal<SettingsTab>,
    target: SettingsTab,
    label_en: &'static str,
    label_zh: &'static str,
    test_id: &'static str,
    icon_markup: &'static str,
) -> impl IntoElement {
    let selected = move || tab.get() == target;
    view()
        .test_id(test_id)
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(move || tr(label_en, label_zh))
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..AccessibilityState::default()
        })
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .px(px(12.0))
        .py(px(9.0))
        .rounded(px(10.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || {
            if selected() {
                theme().border.opacity(0.30)
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .bg(move || {
            if selected() {
                theme().foreground.opacity(0.08)
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.bg(move || theme().foreground.opacity(0.05)))
        .transition_colors()
        .cursor_pointer()
        .active(|s| s.opacity(0.6))
        .on_press(move || tab.set(target))
        .child(
            view()
                .text_color(move || {
                    if selected() {
                        theme().foreground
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
                        theme().foreground
                    } else {
                        theme().muted_foreground
                    }
                }),
        )
}

fn section_header(
    title_en: &'static str,
    title_zh: &'static str,
    description_en: &'static str,
    description_zh: &'static str,
) -> impl IntoElement {
    view()
        .w_full()
        .flex_col()
        .gap(px(6.0))
        .child(
            text(move || tr(title_en, title_zh))
                .role(AccessibilityRole::Header)
                .accessibility_level(2)
                .text_size(px(19.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
        )
        .child(
            text(move || tr(description_en, description_zh))
                .text_size(px(13.0))
                .text_color(move || theme().muted_foreground),
        )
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

// --- General ----------------------------------------------------------------

fn general_tab(store: Store) -> impl IntoElement {
    view()
        .w_full()
        .flex_col()
        .gap(px(24.0))
        .child(section_header(
            "General",
            "通用",
            "Defaults for new sessions in this app.",
            "此应用中新会话的默认设置。",
        ))
        .child(language_card(store))
        .child(title_naming_card(store))
}

fn title_naming_card(store: Store) -> impl IntoElement {
    let enabled = move || store.auto_title_summary_signal().get();
    settings_card(
        view()
            .w_full()
            .flex_row()
            .items_center()
            .gap(px(16.0))
            .px(px(20.0))
            .py(px(18.0))
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        text(move || tr("Refine session titles with AI", "使用 AI 精炼会话标题"))
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().card_foreground),
                    )
                    .child(
                        text(move || {
                            tr(
                                "After the first reply, make one lightweight tool-free call to improve the title. Off by default to avoid extra token usage.",
                                "首轮回复后发起一次轻量的无工具调用改进标题；默认关闭以避免额外 token 消耗。",
                            )
                        })
                            .text_size(px(12.5))
                            .text_color(move || theme().muted_foreground),
                    ),
            )
            .child(
                view()
                    .test_id("setting-auto-title-summary")
                    .accessible(true)
                    .role(AccessibilityRole::Button)
                    .label(move || {
                        format!(
                            "{}: {}",
                            tr("Refine session titles with AI", "使用 AI 精炼会话标题"),
                            if enabled() { tr("On", "已开启") } else { tr("Off", "已关闭") }
                        )
                    })
                    .accessibility_state(move || AccessibilityState {
                        checked: Some(if enabled() {
                            Checked::True
                        } else {
                            Checked::False
                        }),
                        ..AccessibilityState::default()
                    })
                    .flex_none()
                    .px(px(14.0))
                    .py(px(8.0))
                    .rounded_full()
                    .border_1()
                    .border_color(move || {
                        if enabled() {
                            theme().primary
                        } else {
                            theme().border.opacity(0.55)
                        }
                    })
                    .bg(move || {
                        if enabled() {
                            theme().primary.opacity(0.16)
                        } else {
                            theme().muted.opacity(0.45)
                        }
                    })
                    .hover(|s| s.opacity(0.82))
                    .transition_colors()
                    .active(|s| s.opacity(0.65))
                    .cursor_pointer()
                    .on_press(move || {
                        let next = !store.auto_title_summary_signal().get_untracked();
                        store.set_auto_title_summary(next);
                    })
                    .child(
                        text(move || {
                            if enabled() {
                                tr("On", "已开启")
                            } else {
                                tr("Off", "已关闭")
                            }
                        })
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(move || {
                                if enabled() {
                                    theme().primary
                                } else {
                                    theme().muted_foreground
                                }
                            }),
                    ),
            ),
    )
}

fn language_card(store: Store) -> impl IntoElement {
    settings_card(
        view()
            .w_full()
            .flex_col()
            .gap(px(16.0))
            .px(px(20.0))
            .py(px(18.0))
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        text(move || tr("Language", "语言"))
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().card_foreground),
                    )
                    .child(
                        text(move || {
                            tr(
                                "Choose the language of the app interface. Auto follows your system language.",
                                "选择应用界面语言。自动会跟随系统语言。",
                            )
                        })
                        .text_size(px(12.5))
                        .text_color(move || theme().muted_foreground),
                    ),
            )
            .child(language_segmented(store)),
    )
}

fn language_segmented(store: Store) -> impl IntoElement {
    view()
        .w_full()
        .flex_row()
        .gap(px(3.0))
        .p(px(4.0))
        .rounded(px(13.0))
        .border_1()
        .border_color(move || theme().border.opacity(0.45))
        .bg(move || theme().muted.opacity(0.55))
        .child(language_segment(
            store,
            LanguagePreference::Auto,
            "language-auto",
            "Auto",
            "自动",
        ))
        .child(language_segment(
            store,
            LanguagePreference::English,
            "language-en",
            "English",
            "English",
        ))
        .child(language_segment(
            store,
            LanguagePreference::Chinese,
            "language-zh",
            "简体中文",
            "简体中文",
        ))
}

fn language_segment(
    store: Store,
    preference: LanguagePreference,
    test_id: &'static str,
    label_en: &'static str,
    label_zh: &'static str,
) -> impl IntoElement {
    let selected = move || store.language_signal().get() == preference;
    view()
        .test_id(test_id)
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(move || {
            format!(
                "{}: {}",
                tr("Language", "语言"),
                tr(label_en, label_zh)
            )
        })
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..AccessibilityState::default()
        })
        .flex_1()
        .flex_row()
        .items_center()
        .justify_center()
        .py(px(8.0))
        .px(px(10.0))
        .rounded(px(9.0))
        .border_1()
        .border_color(move || {
            if selected() {
                theme().border.opacity(0.7)
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .bg(move || {
            if selected() {
                theme().background.opacity(0.92)
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.opacity(0.85))
        .transition_colors()
        .active(|s| s.opacity(0.65))
        .cursor_pointer()
        .on_press(move || store.set_language(preference))
        .child(
            text(move || tr(label_en, label_zh))
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || {
                    if selected() {
                        theme().foreground
                    } else {
                        theme().muted_foreground
                    }
                }),
        )
}

fn default_agent_card(store: Store) -> impl IntoElement {
    let open = signal(false);
    settings_card(
        view()
            .w_full()
            .flex_col()
            .gap(px(14.0))
            .px(px(20.0))
            .py(px(18.0))
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        text(move || tr("Default Agent for New Sessions", "新会话默认智能体"))
                            .role(AccessibilityRole::Header)
                            .accessibility_level(2)
                            .text_size(px(15.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(move || theme().card_foreground),
                    )
                    .child(
                        text(move || {
                            tr(
                                "New sessions start with this agent selected. Existing sessions are unchanged.",
                                "新会话将默认选中此智能体，现有会话不受影响。",
                            )
                        })
                            .text_size(px(12.5))
                            .text_color(move || theme().muted_foreground),
                    ),
            )
            .child(
                view()
                    .w_full()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        view()
                            .test_id("default-agent-select")
                            .accessible(true)
                            .role(AccessibilityRole::Button)
                            .label(move || {
                                format!(
                                    "{}: {}",
                                    tr("Default agent", "默认智能体"),
                                    store.effective_default_agent().display_name()
                                )
                            })
                            .accessibility_state(move || AccessibilityState {
                                expanded: Some(open.get()),
                                has_popup: true,
                                ..AccessibilityState::default()
                            })
                            .w_full()
                            .h(px(40.0))
                            .flex_row()
                            .items_center()
                            .gap(px(10.0))
                            .px(px(12.0))
                            .rounded(px(10.0))
                            .border_curve(BorderCurve::Continuous)
                            .border_1()
                            .border_color(move || theme().border.opacity(0.55))
                            .bg(move || theme().background.opacity(0.75))
                            .hover(|s| s.bg(move || theme().muted.opacity(0.55)))
                            .transition_colors()
                            .active(|s| s.opacity(0.75))
                            .cursor_pointer()
                            .on_press(move || {
                                let next = !open.get_untracked();
                                open.set(next);
                            })
                            .child(dynamic(move || {
                                let kind = store.effective_default_agent();
                                agent_icon_tile(kind, 24.0).into_element()
                            }))
                            .child(
                                text(move || store.effective_default_agent().display_name())
                                    .flex_1()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(move || theme().card_foreground),
                            )
                            .child(
                                text(move || if open.get() { "▴" } else { "▾" })
                                    .text_size(px(12.0))
                                    .text_color(move || theme().muted_foreground),
                            ),
                    )
                    .child(when(
                        move || open.get(),
                        move || {
                            view()
                                .w_full()
                                .flex_col()
                                .gap(px(2.0))
                                .p(px(4.0))
                                .rounded(px(12.0))
                                .border_1()
                                .border_color(move || theme().border.opacity(0.45))
                                .bg(move || theme().card.opacity(0.96))
                                .child(each(
                                    move || {
                                        store
                                            .agents_signal()
                                            .get()
                                            .into_iter()
                                            .filter(|status| status.selectable())
                                            .map(|status| status.kind)
                                            .collect::<Vec<_>>()
                                    },
                                    |kind: &ProviderKind| kind.as_str(),
                                    move |kind, _| {
                                        default_agent_option(store, kind.get(), open)
                                    },
                                ))
                                .child(when(
                                    move || {
                                        store.agents_signal().with(|list| {
                                            !list.iter().any(|status| status.selectable())
                                        })
                                    },
                                    move || {
                                        view().px(px(10.0)).py(px(10.0)).child(
                                            text(move || {
                                                tr(
                                                    "No agents available. Enable a detected agent first.",
                                                    "没有可用的智能体。请先启用已检测到的智能体。",
                                                )
                                            })
                                            .text_size(px(12.5))
                                            .text_color(move || theme().muted_foreground),
                                        )
                                    },
                                ))
                        },
                    )),
            ),
    )
}

fn agent_icon_tile(kind: ProviderKind, size: f32) -> impl IntoElement {
    view()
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

fn default_agent_option(
    store: Store,
    kind: ProviderKind,
    open: Signal<bool>,
) -> impl IntoElement {
    let selected = move || store.effective_default_agent() == kind;
    view()
        .test_id(match kind {
            ProviderKind::Claude => "default-agent-claude",
            ProviderKind::Pi => "default-agent-pi",
            ProviderKind::Codex => "default-agent-codex",
            ProviderKind::Qoder => "default-agent-qoder",
            ProviderKind::CodeBuddy => "default-agent-codebuddy",
        })
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(move || {
            format!(
                "{}: {}",
                tr("Default agent", "默认智能体"),
                kind.display_name()
            )
        })
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..AccessibilityState::default()
        })
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .px(px(10.0))
        .py(px(9.0))
        .rounded(px(8.0))
        .bg(move || {
            if selected() {
                theme().secondary
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.bg(move || theme().muted))
        .transition_colors()
        .active(|s| s.opacity(0.75))
        .cursor_pointer()
        .on_press(move || {
            store.set_default_agent(kind);
            open.set(false);
        })
        .child(agent_icon_tile(kind, 24.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_col()
                .gap(px(1.0))
                .child(
                    text(kind.display_name())
                        .text_size(px(13.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || theme().card_foreground),
                )
                .child(
                    text(kind.command())
                        .text_size(px(11.5))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(when(
            move || selected(),
            move || {
                text("✓")
                    .text_size(px(13.0))
                    .text_color(move || theme().primary)
            },
        ))
}

// --- Appearance -------------------------------------------------------------

fn appearance_tab(store: Store) -> impl IntoElement {
    view()
        .w_full()
        .flex_col()
        .gap(px(24.0))
        .child(section_header(
            "Appearance",
            "外观",
            "Choose how the app looks. System follows your computer's light or dark mode.",
            "选择应用的显示方式。跟随系统会自动匹配电脑的浅色或深色模式。",
        ))
        .child(settings_card(
            view()
                .w_full()
                .flex_col()
                .gap(px(16.0))
                .px(px(20.0))
                .py(px(18.0))
                .child(
                    text(move || tr("Theme", "主题"))
                        .text_size(px(13.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || theme().card_foreground),
                )
                .child(theme_segmented(store))
                .child(appearance_preview()),
        ))
}

fn theme_segmented(store: Store) -> impl IntoElement {
    view()
        .w_full()
        .flex_row()
        .gap(px(3.0))
        .p(px(4.0))
        .rounded(px(13.0))
        .border_1()
        .border_color(move || theme().border.opacity(0.45))
        .bg(move || theme().muted.opacity(0.55))
        .child(theme_segment(
            store,
            ThemePreference::System,
            "System",
            "跟随系统",
            "appearance-system",
            MONITOR_ICON,
        ))
        .child(theme_segment(
            store,
            ThemePreference::Light,
            "Light",
            "浅色",
            "appearance-light",
            SUN_ICON,
        ))
        .child(theme_segment(
            store,
            ThemePreference::Dark,
            "Dark",
            "深色",
            "appearance-dark",
            MOON_ICON,
        ))
}

fn theme_segment(
    store: Store,
    preference: ThemePreference,
    label_en: &'static str,
    label_zh: &'static str,
    test_id: &'static str,
    icon_markup: &'static str,
) -> impl IntoElement {
    let selected = move || store.theme_signal().get() == preference;
    view()
        .test_id(test_id)
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(move || format!("{}: {}", tr("Appearance", "外观"), tr(label_en, label_zh)))
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..AccessibilityState::default()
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
        .border_color(move || {
            if selected() {
                theme().border.opacity(0.7)
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .bg(move || {
            if selected() {
                theme().background.opacity(0.92)
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.opacity(0.85))
        .transition_colors()
        .active(|s| s.opacity(0.65))
        .cursor_pointer()
        .on_press(move || store.set_theme(preference))
        .child(
            view()
                .text_color(move || {
                    if selected() {
                        theme().foreground
                    } else {
                        theme().muted_foreground
                    }
                })
                .child(icon(icon_markup)),
        )
        .child(
            text(move || tr(label_en, label_zh))
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || {
                    if selected() {
                        theme().foreground
                    } else {
                        theme().muted_foreground
                    }
                }),
        )
}

fn appearance_preview() -> impl IntoElement {
    view()
        .w_full()
        .flex_col()
        .rounded(px(14.0))
        .border_1()
        .border_color(move || theme().border.opacity(0.55))
        .bg(move || theme().background.opacity(0.78))
        .shadow_sm()
        .overflow_hidden()
        .child(
            view()
                .w_full()
                .h(px(32.0))
                .px(px(12.0))
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .bg(move || theme().secondary.opacity(0.7))
                .children((0..3).map(|_| {
                    view()
                        .w(px(7.0))
                        .h(px(7.0))
                        .rounded(px(4.0))
                        .bg(move || theme().muted_foreground.opacity(0.4))
                }))
                .child(
                    text(move || tr("Preview", "预览"))
                        .text_size(px(10.5))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            view()
                .w_full()
                .px(px(16.0))
                .py(px(14.0))
                .flex_col()
                .gap(px(12.0))
                .child(
                    text(move || {
                        tr(
                            "The quick brown fox jumps over the lazy dog.",
                            "敏捷的棕色狐狸跳过了懒狗。",
                        )
                    })
                        .text_size(px(13.0))
                        .text_color(move || theme().foreground),
                )
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            view()
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(6.0))
                                .bg(move || theme().primary)
                                .child(
                                    text(move || tr("Primary", "主色"))
                                        .text_size(px(11.5))
                                        .text_color(move || theme().primary_foreground),
                                ),
                        )
                        .child(
                            view()
                                .px(px(10.0))
                                .py(px(4.0))
                                .rounded(px(6.0))
                                .border_1()
                                .border_color(move || theme().border)
                                .bg(move || theme().card)
                                .child(
                                    text(move || tr("Card", "卡片"))
                                        .text_size(px(11.5))
                                        .text_color(move || theme().card_foreground),
                                ),
                        )
                        .child(
                            text(move || tr("Muted", "次要"))
                                .text_size(px(11.5))
                                .text_color(move || theme().muted_foreground),
                        ),
                ),
        )
}

// --- Agents -----------------------------------------------------------------

fn agents_tab(store: Store, agents: Signal<Vec<AgentStatus>>) -> impl IntoElement {
    view()
        .w_full()
        .flex_col()
        .gap(px(20.0))
        .child(section_header(
            "Agents",
            "智能体",
            "Choose the default agent and manage the CLIs installed on this machine.",
            "选择新会话的默认智能体，并管理本机已安装的命令行工具。",
        ))
        .child(default_agent_card(store))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(14.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            text(move || tr("Local Agents", "本地智能体"))
                                .role(AccessibilityRole::Header)
                                .accessibility_level(2)
                                .text_size(px(19.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            text(move || {
                                tr(
                                    "Automatically detect installed agent CLIs. Disabled agents won't appear in the composer's agent selector.",
                                    "自动检测本机已安装的智能体命令行工具。停用后的智能体不会出现在输入框的智能体选择器中。",
                                )
                            })
                                .text_size(px(13.0))
                                .text_color(move || theme().muted_foreground),
                        ),
                )
                .child(panel_button(
                    "Rescan",
                    "重新扫描",
                    "agents-refresh",
                    false,
                    move || store.refresh_agents(),
                )),
        )
        .child(
            view()
                .w_full()
                .flex_col()
                .gap(px(10.0))
                .child(each(
                    agents,
                    |status: &AgentStatus| status.kind.as_str(),
                    move |status, _| agent_row(store, status),
                )),
        )
}

fn agent_row(store: Store, status: ReadSignal<AgentStatus>) -> impl IntoElement {
    let kind = status.get_untracked().kind;
    view()
        .test_id(match kind {
            ProviderKind::Claude => "agent-row-claude",
            ProviderKind::Pi => "agent-row-pi",
            ProviderKind::Codex => "agent-row-codex",
            ProviderKind::Qoder => "agent-row-qoder",
            ProviderKind::CodeBuddy => "agent-row-codebuddy",
        })
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(14.0))
        .px(px(16.0))
        .py(px(14.0))
        .rounded(px(15.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.45))
        .bg(move || theme().card.opacity(0.80))
        .child(agent_icon_tile(kind, 32.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_col()
                .gap(px(3.0))
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            text(kind.display_name())
                                .text_size(px(14.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(move || theme().card_foreground),
                        )
                        .child(dynamic(move || {
                            let snapshot = status.get();
                            if let Some(version) = snapshot.version {
                                text(version)
                                    .test_id(match kind {
                                        ProviderKind::Claude => "agent-version-claude",
                                        ProviderKind::Pi => "agent-version-pi",
                                        ProviderKind::Codex => "agent-version-codex",
                                        ProviderKind::Qoder => "agent-version-qoder",
                                        ProviderKind::CodeBuddy => "agent-version-codebuddy",
                                    })
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded(px(5.0))
                                    .bg(move || theme().muted.opacity(0.7))
                                    .text_size(px(11.0))
                                    .text_color(move || theme().muted_foreground)
                                    .into_element()
                            } else {
                                view().into_element()
                            }
                        })),
                )
                .child(
                    text(move || {
                        let snapshot = status.get();
                        snapshot
                            .path
                            .unwrap_or_else(|| format!("{} command not found", kind.command()))
                    })
                    .text_size(px(11.5))
                    .text_color(move || theme().muted_foreground)
                    .truncate(),
                ),
        )
        .child(
            text(move || {
                if status.get().installed {
                    tr("Detected", "已检测")
                } else {
                    tr("Not detected", "未检测")
                }
            })
            .text_size(px(12.5))
            .text_color(move || {
                if status.get().installed {
                    theme().primary
                } else {
                    theme().muted_foreground
                }
            }),
        )
        .child(dynamic(move || {
            if status.get().installed {
                toggle_button(store, kind, status).into_element()
            } else {
                text(move || tr("Unavailable", "不可用"))
                    .text_size(px(12.0))
                    .text_color(move || theme().muted_foreground)
                    .into_element()
            }
        }))
}

fn toggle_button(
    store: Store,
    kind: ProviderKind,
    status: ReadSignal<AgentStatus>,
) -> impl IntoElement {
    let enabled = move || status.get().enabled;
    view()
        .test_id(match kind {
            ProviderKind::Claude => "agent-toggle-claude",
            ProviderKind::Pi => "agent-toggle-pi",
            ProviderKind::Codex => "agent-toggle-codex",
            ProviderKind::Qoder => "agent-toggle-qoder",
            ProviderKind::CodeBuddy => "agent-toggle-codebuddy",
        })
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(move || {
            if enabled() {
                format!("{} {}", tr("Disable", "停用"), kind.display_name())
            } else {
                format!("{} {}", tr("Enable", "启用"), kind.display_name())
            }
        })
        .accessibility_state(move || AccessibilityState {
            checked: Some(if enabled() {
                Checked::True
            } else {
                Checked::False
            }),
            ..AccessibilityState::default()
        })
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .active(|s| s.opacity(0.75))
        .cursor_pointer()
        .on_press(move || store.toggle_agent(kind))
        .child(
            text(move || {
                if enabled() {
                    tr("Enabled", "已启用")
                } else {
                    tr("Disabled", "已停用")
                }
            })
                .text_size(px(12.0))
                .text_color(move || {
                    if enabled() {
                        theme().foreground
                    } else {
                        theme().muted_foreground
                    }
                }),
        )
        .child(
            view()
                .w(px(40.0))
                .h(px(22.0))
                .rounded(px(11.0))
                .px(px(2.0))
                .flex_row()
                .items_center()
                .bg(move || {
                    if enabled() {
                        theme().primary
                    } else {
                        theme().muted
                    }
                })
                .transition_colors()
                .child(
                    view()
                        .w(px(18.0))
                        .h(px(18.0))
                        .rounded(px(9.0))
                        .bg(AdaptiveColor::rgb(0xffffff, 0xffffff))
                        .ml(move || if enabled() { px(18.0) } else { px(0.0) }),
                ),
        )
}

fn panel_button(
    label_en: &'static str,
    label_zh: &'static str,
    test_id: &'static str,
    primary: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    view()
        .test_id(test_id)
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(move || tr(label_en, label_zh))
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
