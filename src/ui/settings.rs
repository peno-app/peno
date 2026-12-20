//! Settings panel: General, Appearance and locally detected agents.

use nsh_base::theme;
use nsh_core::element::{ImageSrc, svg};
use nsh_core::prelude::*;
use nsh_core::Checked;

use crate::agent::provider::ProviderKind;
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
        .flex_col()
        .bg(move || theme().background)
        .child(
            view()
                .w_full()
                .flex_none()
                .h(px(46.0))
                .px(px(16.0))
                .flex_row()
                .items_center()
                .gap(px(10.0))
                .border_b_1()
                .border_b_color(move || theme().border)
                .child(
                    view()
                        .test_id("settings-close")
                        .accessible(true)
                        .role(AccessibilityRole::Button)
                        .label("Back")
                        .flex_row()
                        .items_center()
                        .gap(px(5.0))
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .hover(|s| s.bg(move || theme().muted))
                        .transition_colors()
                        .active(|s| s.opacity(0.7))
                        .cursor_pointer()
                        .on_press(move || store.close_settings())
                        .child(
                            text("←")
                                .text_size(px(13.0))
                                .text_color(move || theme().muted_foreground),
                        )
                        .child(
                            text("Back")
                                .text_size(px(12.0))
                                .text_color(move || theme().foreground),
                        ),
                )
                .child(
                    text("Settings")
                        .role(AccessibilityRole::Header)
                        .accessibility_level(1)
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD),
                ),
        )
        .child(
            view()
                .flex_1()
                .w_full()
                .min_h(px(0.0))
                .flex_row()
                .overflow_hidden()
                .child(settings_nav(tab))
                .child(
                    scroll().flex_1().w_full().child(
                        view()
                            .w_full()
                            .max_w(px(760.0))
                            .px(px(32.0))
                            .py(px(26.0))
                            .flex_col()
                            .gap(px(18.0))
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
        .w(px(190.0))
        .flex_none()
        .h_full()
        .px(px(10.0))
        .py(px(14.0))
        .flex_col()
        .gap(px(2.0))
        .border_r_1()
        .border_r_color(move || theme().border)
        .child(nav_item(tab, SettingsTab::General, "General", "settings-nav-general", SLIDERS_ICON))
        .child(nav_item(tab, SettingsTab::Appearance, "Appearance", "settings-nav-appearance", SUN_ICON))
        .child(nav_item(tab, SettingsTab::Agents, "Agents", "settings-nav-agents", TERMINAL_ICON))
}

fn nav_item(
    tab: Signal<SettingsTab>,
    target: SettingsTab,
    label: &'static str,
    test_id: &'static str,
    icon_markup: &'static str,
) -> impl IntoElement {
    let selected = move || tab.get() == target;
    view()
        .test_id(test_id)
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(label)
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..AccessibilityState::default()
        })
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(9.0))
        .px(px(10.0))
        .py(px(7.0))
        .rounded(px(7.0))
        .bg(move || {
            if selected() {
                theme().secondary
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.bg(move || theme().muted))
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
            text(label)
                .text_size(px(13.0))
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

fn section_header(title: &'static str, description: &'static str) -> impl IntoElement {
    view()
        .w_full()
        .flex_col()
        .gap(px(4.0))
        .child(
            text(title)
                .role(AccessibilityRole::Header)
                .accessibility_level(2)
                .text_size(px(17.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().foreground),
        )
        .child(
            text(description)
                .text_size(px(12.0))
                .text_color(move || theme().muted_foreground),
        )
}

fn settings_card(content: impl IntoElement) -> impl IntoElement {
    view()
        .w_full()
        .rounded(px(12.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .overflow_hidden()
        .child(content)
}

// --- General ----------------------------------------------------------------

fn general_tab(store: Store) -> impl IntoElement {
    view()
        .w_full()
        .flex_col()
        .gap(px(18.0))
        .child(section_header(
            "General",
            "Defaults for new sessions in this app.",
        ))
        .child(settings_card(
            view()
                .w_full()
                .flex_col()
                .gap(px(6.0))
                .px(px(16.0))
                .py(px(14.0))
                .child(
                    text("Default Agent for New Sessions")
                        .role(AccessibilityRole::Header)
                        .accessibility_level(2)
                        .text_size(px(14.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().card_foreground),
                )
                .child(
                    text("New sessions start with this agent selected. Existing sessions are unchanged.")
                        .text_size(px(12.0))
                        .text_color(move || theme().muted_foreground),
                ),
        ))
        .child(settings_card(
            view()
                .w_full()
                .flex_col()
                .py(px(6.0))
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
                    move |kind, _| default_agent_option(store, kind.get()),
                ))
                .child(when(
                    move || {
                        store
                            .agents_signal()
                            .with(|list| !list.iter().any(|status| status.selectable()))
                    },
                    move || {
                        view().px(px(14.0)).py(px(12.0)).child(
                            text("No agents available. Enable a detected agent first.")
                                .text_size(px(12.0))
                                .text_color(move || theme().muted_foreground),
                        )
                    },
                )),
        ))
}

fn default_agent_option(store: Store, kind: ProviderKind) -> impl IntoElement {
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
        .label(move || format!("Default agent: {}", kind.display_name()))
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..AccessibilityState::default()
        })
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(10.0))
        .px(px(14.0))
        .py(px(10.0))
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
        .on_press(move || store.set_default_agent(kind))
        .child(
            view()
                .w(px(26.0))
                .h(px(26.0))
                .rounded(px(7.0))
                .bg(move || theme().muted)
                .items_center()
                .justify_center()
                .text_color(move || theme().muted_foreground)
                .child(icon(TERMINAL_ICON)),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_col()
                .gap(px(1.0))
                .child(
                    text(kind.display_name())
                        .text_size(px(13.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || theme().card_foreground),
                )
                .child(
                    text(kind.command())
                        .text_size(px(11.0))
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
        .gap(px(18.0))
        .child(section_header(
            "Appearance",
            "Choose how the app looks. System follows your computer's light or dark mode.",
        ))
        .child(settings_card(
            view()
                .w_full()
                .flex_col()
                .gap(px(14.0))
                .px(px(16.0))
                .py(px(14.0))
                .child(
                    text("Theme")
                        .text_size(px(13.0))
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
        .gap(px(2.0))
        .p(px(3.0))
        .rounded(px(9.0))
        .bg(move || theme().muted)
        .child(theme_segment(
            store,
            ThemePreference::System,
            "System",
            "appearance-system",
            MONITOR_ICON,
        ))
        .child(theme_segment(
            store,
            ThemePreference::Light,
            "Light",
            "appearance-light",
            SUN_ICON,
        ))
        .child(theme_segment(
            store,
            ThemePreference::Dark,
            "Dark",
            "appearance-dark",
            MOON_ICON,
        ))
}

fn theme_segment(
    store: Store,
    preference: ThemePreference,
    label: &'static str,
    test_id: &'static str,
    icon_markup: &'static str,
) -> impl IntoElement {
    let selected = move || store.theme_signal().get() == preference;
    view()
        .test_id(test_id)
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(format!("Appearance: {label}"))
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..AccessibilityState::default()
        })
        .flex_1()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .py(px(6.0))
        .px(px(8.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(move || {
            if selected() {
                theme().border
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .bg(move || {
            if selected() {
                theme().background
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
            text(label)
                .text_size(px(12.0))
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
        .rounded(px(10.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().background)
        .overflow_hidden()
        .child(
            view()
                .w_full()
                .h(px(28.0))
                .px(px(10.0))
                .flex_row()
                .items_center()
                .gap(px(5.0))
                .bg(move || theme().secondary)
                .children((0..3).map(|_| {
                    view()
                        .w(px(7.0))
                        .h(px(7.0))
                        .rounded(px(4.0))
                        .bg(move || theme().muted_foreground.opacity(0.4))
                }))
                .child(
                    text("Preview")
                        .text_size(px(10.5))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            view()
                .w_full()
                .px(px(14.0))
                .py(px(12.0))
                .flex_col()
                .gap(px(10.0))
                .child(
                    text("The quick brown fox jumps over the lazy dog.")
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
                                    text("Primary")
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
                                    text("Card")
                                        .text_size(px(11.5))
                                        .text_color(move || theme().card_foreground),
                                ),
                        )
                        .child(
                            text("Muted")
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
        .gap(px(16.0))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .flex_col()
                        .gap(px(4.0))
                        .child(
                            text("Local Agents")
                                .role(AccessibilityRole::Header)
                                .accessibility_level(2)
                                .text_size(px(17.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(move || theme().foreground),
                        )
                        .child(
                            text("Automatically detect installed agent CLIs. Disabled agents won't appear in the composer's agent selector.")
                                .text_size(px(12.0))
                                .text_color(move || theme().muted_foreground),
                        ),
                )
                .child(panel_button(
                    "Rescan",
                    "agents-refresh",
                    false,
                    move || store.refresh_agents(),
                )),
        )
        .child(
            view()
                .w_full()
                .flex_col()
                .gap(px(8.0))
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
        .gap(px(12.0))
        .px(px(14.0))
        .py(px(12.0))
        .rounded(px(11.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(
            view()
                .w(px(28.0))
                .h(px(28.0))
                .rounded(px(8.0))
                .bg(move || theme().muted)
                .items_center()
                .justify_center()
                .text_color(move || theme().muted_foreground)
                .child(icon(TERMINAL_ICON)),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_col()
                .gap(px(3.0))
                .child(
                    text(kind.display_name())
                        .text_size(px(13.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(move || theme().card_foreground),
                )
                .child(
                    text(move || {
                        let snapshot = status.get();
                        snapshot
                            .path
                            .unwrap_or_else(|| format!("{} command not found", kind.command()))
                    })
                    .text_size(px(11.0))
                    .text_color(move || theme().muted_foreground)
                    .truncate(),
                ),
        )
        .child(
            text(move || {
                if status.get().installed {
                    "Detected"
                } else {
                    "Not detected"
                }
            })
            .text_size(px(12.0))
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
                text("Unavailable")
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
                format!("Disable {}", kind.display_name())
            } else {
                format!("Enable {}", kind.display_name())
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
            text(move || if enabled() { "Enabled" } else { "Disabled" })
                .text_size(px(11.5))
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
                .w(px(36.0))
                .h(px(20.0))
                .rounded(px(10.0))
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
                        .w(px(16.0))
                        .h(px(16.0))
                        .rounded(px(8.0))
                        .bg(AdaptiveColor::rgb(0xffffff, 0xffffff))
                        .ml(move || if enabled() { px(16.0) } else { px(0.0) }),
                ),
        )
}

fn panel_button(
    label: &'static str,
    test_id: &'static str,
    primary: bool,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    view()
        .test_id(test_id)
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(label)
        .px(px(12.0))
        .py(px(6.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(move || {
            if primary {
                theme().primary
            } else {
                theme().border
            }
        })
        .bg(move || {
            if primary {
                theme().primary
            } else {
                theme().card
            }
        })
        .hover(|s| s.bg(move || theme().muted))
        .transition_colors()
        .active(|s| s.opacity(0.7))
        .cursor_pointer()
        .on_press(move || on_press())
        .child(
            text(label)
                .text_size(px(12.0))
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
