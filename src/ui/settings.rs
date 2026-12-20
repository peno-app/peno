//! Settings panel: locally detected agents with manual enable/disable.

use nsh_base::theme;
use nsh_core::prelude::*;
use nsh_core::Checked;

use crate::agent::provider::ProviderKind;
use crate::state::{AgentStatus, Store};

pub fn settings_panel(store: Store) -> impl IntoElement {
    let agents = store.agents_signal();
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
                .px(px(24.0))
                .py(px(12.0))
                .flex_row()
                .items_center()
                .gap(px(12.0))
                .border_b_1()
                .border_b_color(move || theme().border)
                .child(
                    text("Settings")
                        .role(AccessibilityRole::Header)
                        .accessibility_level(1)
                        .flex_1()
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(panel_button("Back", "settings-close", false, move || {
                    store.close_settings();
                })),
        )
        .child(
            scroll().flex_1().w_full().child(
                view()
                    .w_full()
                    .max_w(px(720.0))
                    .px(px(24.0))
                    .py(px(22.0))
                    .flex_col()
                    .gap(px(14.0))
                    .child(default_agent_section(store))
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
                                            .text_size(px(15.0))
                                            .font_weight(FontWeight::SEMIBOLD),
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
                    .child(each(
                        agents,
                        |status: &AgentStatus| status.kind.as_str(),
                        move |status, _| agent_row(store, status),
                    )),
            ),
        )
}

fn default_agent_section(store: Store) -> impl IntoElement {
    view()
        .w_full()
        .flex_col()
        .gap(px(10.0))
        .px(px(14.0))
        .py(px(12.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(
            view()
                .w_full()
                .flex_col()
                .gap(px(4.0))
                .child(
                    text("Default Agent for New Sessions")
                        .role(AccessibilityRole::Header)
                        .accessibility_level(2)
                        .text_size(px(15.0))
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    text("New sessions start with this agent selected. Existing sessions are unchanged.")
                        .text_size(px(12.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(8.0))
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
                        text("No agents available. Enable a detected agent first.")
                            .text_size(px(12.0))
                            .text_color(move || theme().muted_foreground)
                    },
                )),
        )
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
        .px(px(12.0))
        .py(px(6.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(move || {
            if selected() {
                theme().primary
            } else {
                theme().border
            }
        })
        .bg(move || {
            if selected() {
                theme().accent
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .active(|s| s.opacity(0.75))
        .cursor_pointer()
        .on_press(move || store.set_default_agent(kind))
        .child(
            text(move || {
                if selected() {
                    format!("✓ {}", kind.display_name())
                } else {
                    kind.display_name().to_owned()
                }
            })
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(move || {
                if selected() {
                    theme().primary
                } else {
                    theme().foreground
                }
            }),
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
        .rounded(px(10.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_col()
                .gap(px(3.0))
                .child(
                    text(kind.display_name())
                        .text_size(px(14.0))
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
        .label(move || format!("Enable {}", kind.display_name()))
        .accessibility_state(move || AccessibilityState {
            checked: Some(if status.get().enabled {
                Checked::True
            } else {
                Checked::False
            }),
            ..AccessibilityState::default()
        })
        .px(px(12.0))
        .py(px(6.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(move || {
            if status.get().enabled {
                theme().primary
            } else {
                theme().border
            }
        })
        .bg(move || {
            if status.get().enabled {
                theme().primary
            } else {
                theme().muted
            }
        })
        .active(|s| s.opacity(0.75))
        .cursor_pointer()
        .on_press(move || store.toggle_agent(kind))
        .child(
            text(move || {
                if status.get().enabled {
                    "Enabled"
                } else {
                    "Disabled"
                }
            })
            .text_size(px(12.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(move || {
                if status.get().enabled {
                    theme().primary_foreground
                } else {
                    theme().muted_foreground
                }
            }),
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
