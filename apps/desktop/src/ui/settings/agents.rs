//! Settings Agents tab: default agent/model and local CLI management.

use super::general::{default_agent_card, default_model_card};
use super::*;

pub(super) fn agents_tab(store: Store, agents: Signal<Vec<AgentStatus>>) -> impl IntoElement {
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
        .child(default_model_card(store))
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
            ProviderKind::Antigravity => "agent-row-antigravity",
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
        .border_color(move || {
            if status.get().enabled {
                theme().border.opacity(0.45)
            } else {
                theme().border.opacity(0.22)
            }
        })
        .bg(move || {
            if status.get().enabled {
                theme().card.opacity(0.80)
            } else {
                theme().muted.opacity(0.35)
            }
        })
        .opacity(move || if status.get().enabled { 1.0_f32 } else { 0.55_f32 })
        .transition_colors()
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
                                        ProviderKind::Antigravity => "agent-version-antigravity",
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
                let snapshot = status.get();
                if snapshot.installed && snapshot.enabled {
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
    switch()
        .test_id(match kind {
            ProviderKind::Claude => "agent-toggle-claude",
            ProviderKind::Pi => "agent-toggle-pi",
            ProviderKind::Codex => "agent-toggle-codex",
            ProviderKind::Qoder => "agent-toggle-qoder",
            ProviderKind::CodeBuddy => "agent-toggle-codebuddy",
            ProviderKind::Antigravity => "agent-toggle-antigravity",
        })
        .checked(enabled)
        .on_change(move |next: &bool| {
            if *next != enabled() {
                store.toggle_agent(kind);
            }
        })
        .accessibility_label(move || {
            Some(SharedString::from(if enabled() {
                format!("{} {}", tr("Disable", "停用"), kind.display_name())
            } else {
                format!("{} {}", tr("Enable", "启用"), kind.display_name())
            }))
        })
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .active(|s| s.opacity(0.75))
        .cursor_pointer()
        .track_style(|s| {
            s.w(px(40.0))
                .h(px(22.0))
                .rounded(px(11.0))
                .p(px(2.0))
                .flex_row()
                .items_center()
                .bg(theme().muted)
                .checked(|s| s.bg(theme().primary))
        })
        .thumb_style(|s| {
            s.w(px(18.0))
                .h(px(18.0))
                .rounded(px(9.0))
                .bg(AdaptiveColor::rgb(0xffffff, 0xffffff))
                .ml(px(0.0))
                .checked(|s| s.ml(px(18.0)))
        })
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
}
