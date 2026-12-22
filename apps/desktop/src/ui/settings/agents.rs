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
                    move |status, _| agent_card(store, status),
                )),
        )
}

const CHEVRON_RIGHT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#;
const LAUNCH_EFFORT_DEFAULT: &str = "__default__";

fn agent_key(kind: ProviderKind) -> &'static str {
    match kind {
        ProviderKind::Claude => "claude",
        ProviderKind::Pi => "pi",
        ProviderKind::Codex => "codex",
        ProviderKind::Qoder => "qoder",
        ProviderKind::CodeBuddy => "codebuddy",
        ProviderKind::Antigravity => "antigravity",
    }
}

fn effort_label(id: &str) -> String {
    match id {
        "off" | "none" | "disabled" => tr("Off", "关闭"),
        "minimal" => tr("Minimal", "极简"),
        "low" => tr("Low", "低"),
        "medium" => tr("Medium", "中"),
        "high" => tr("High", "高"),
        "xhigh" => tr("Extra high", "超高"),
        "max" => tr("Max", "最高"),
        "ultra" => tr("Ultra", "Ultra"),
        "persistent" => tr("Persistent", "Persistent"),
        _ => id.to_owned(),
    }
}

fn launch_field_label(label_en: &'static str, label_zh: &'static str) -> impl IntoElement {
    text(move || tr(label_en, label_zh))
        .text_size(px(11.5))
        .text_color(move || theme().muted_foreground)
}

fn reset_button(
    test_id: String,
    accessibility_label: SharedString,
    on_press: impl Fn() + 'static,
) -> impl IntoElement {
    button()
        .test_id(&test_id)
        .accessibility_label(move || Some(accessibility_label.clone()))
        .h(px(32.0))
        .px(px(9.0))
        .rounded(px(7.0))
        .flex_none()
        .flex_row()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .transition_colors()
        .hover(|s| s.bg(move || theme().foreground.opacity(0.06)))
        .active(|s| s.opacity(0.7))
        .on_press(move || on_press())
        .child(
            text(move || tr("Reset", "重置"))
                .text_size(px(11.5))
                .text_color(move || theme().muted_foreground),
        )
}

fn launch_toggle_button(store: Store, kind: ProviderKind, open: Signal<bool>) -> impl IntoElement {
    button()
        .test_id(match kind {
            ProviderKind::Claude => "agent-launch-claude",
            ProviderKind::Pi => "agent-launch-pi",
            ProviderKind::Codex => "agent-launch-codex",
            ProviderKind::Qoder => "agent-launch-qoder",
            ProviderKind::CodeBuddy => "agent-launch-codebuddy",
            ProviderKind::Antigravity => "agent-launch-antigravity",
        })
        .expanded(move || Some(open.get()))
        .accessibility_label(move || {
            Some(SharedString::from(if open.get() {
                format!("{} {}", tr("Hide", "收起"), kind.display_name())
            } else {
                format!("{} {}", tr("Show", "展开"), kind.display_name())
            }))
        })
        .flex_none()
        .w(px(28.0))
        .h(px(28.0))
        .rounded(px(7.0))
        .flex_row()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .transition_colors()
        .hover(|s| s.bg(move || theme().foreground.opacity(0.06)))
        .active(|s| s.opacity(0.7))
        .on_press(move || {
            if !open.with_untracked(|value| *value) {
                store.ensure_agent_models_loaded(kind);
            }
            open.update(|value| *value = !*value);
        })
        .child(launch_disclosure_chevron(open))
}

fn launch_disclosure_chevron(open: Signal<bool>) -> impl IntoElement {
    let angle = animated_value(0.0);
    effect(move || {
        let target = if open.get() { 90.0 } else { 0.0 };
        if reduce_motion() {
            angle.set(target);
        } else {
            let _ = angle.timing(target, 140.0, Easing::EaseOut);
        }
    });
    view()
        .flex_none()
        .w(px(14.0))
        .h(px(14.0))
        .items_center()
        .justify_center()
        .text_color(move || theme().muted_foreground)
        .bind_rotate(&angle)
        .child(
            svg(ImageSrc::svg_markup(CHEVRON_RIGHT_ICON))
                .flex_none()
                .w(px(13.0))
                .h(px(13.0)),
        )
}

fn agent_card(store: Store, status: ReadSignal<AgentStatus>) -> impl IntoElement {
    let kind = status.get_untracked().kind;
    let launches = store.agent_launch_signal();
    let open = signal(store.agent_launch_config(kind).is_configured());
    if open.with_untracked(|value| *value) {
        store.ensure_agent_models_loaded(kind);
    }
    let has_command = move || {
        launches
            .get()
            .get(&kind)
            .is_some_and(|config| config.has_command())
    };
    let available = move || status.get().installed || has_command();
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
        .flex_col()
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
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(14.0))
                .px(px(16.0))
                .py(px(14.0))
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
                                let config = launches
                                    .get()
                                    .get(&kind)
                                    .cloned()
                                    .unwrap_or_default();
                                let mut summary = if !config.command.trim().is_empty() {
                                    config.command.trim().to_owned()
                                } else if let Some(path) = snapshot.path {
                                    path
                                } else {
                                    format!("{} command not found", kind.command())
                                };
                                if !config.arguments.trim().is_empty() {
                                    summary.push(' ');
                                    summary.push_str(config.arguments.trim());
                                }
                                summary
                            })
                            .font_family("monospace")
                            .text_size(px(11.0))
                            .text_color(move || theme().muted_foreground)
                            .truncate(),
                        ),
                )
                .child(
                    text(move || {
                        if status.get().installed {
                            tr("Detected", "已检测")
                        } else if has_command() {
                            tr("Custom", "自定义")
                        } else {
                            tr("Not detected", "未检测")
                        }
                    })
                    .text_size(px(12.5))
                    .text_color(move || {
                        let snapshot = status.get();
                        if available() && snapshot.enabled {
                            theme().primary
                        } else {
                            theme().muted_foreground
                        }
                    }),
                )
                .child(dynamic(move || {
                    if available() {
                        toggle_button(store, kind, status).into_element()
                    } else {
                        text(move || tr("Unavailable", "不可用"))
                            .text_size(px(12.0))
                            .text_color(move || theme().muted_foreground)
                            .into_element()
                    }
                }))
                .child(launch_toggle_button(store, kind, open)),
        )
        .child(when(
            move || open.get(),
            move || launch_panel(store, status, kind),
        ))
}

fn launch_panel(store: Store, status: ReadSignal<AgentStatus>, kind: ProviderKind) -> impl IntoElement {
    let launches = store.agent_launch_signal();
    let has_command = move || {
        launches
            .get()
            .get(&kind)
            .is_some_and(|config| config.has_command())
    };
    let available = move || status.get().installed || has_command();
    let command = move || {
        launches
            .get()
            .get(&kind)
            .map(|config| config.command.clone())
            .unwrap_or_default()
    };
    let arguments = move || {
        launches
            .get()
            .get(&kind)
            .map(|config| config.arguments.clone())
            .unwrap_or_default()
    };
    let env = move || {
        launches
            .get()
            .get(&kind)
            .map(|config| config.env.clone())
            .unwrap_or_default()
    };
    let effort_options = move || store.agent_launch_effort_options(kind);
    let command_overridden = move || !command().trim().is_empty();
    let arguments_overridden = move || !arguments().trim().is_empty();
    let env_overridden = move || !env().trim().is_empty();
    view()
        .w_full()
        .flex_col()
        .gap(px(10.0))
        .pl(px(62.0))
        .pr(px(16.0))
        .pb(px(14.0))
        .pt(px(10.0))
        .border_t_1()
        .border_t_color(move || theme().border.opacity(0.25))
        .child(
            view()
                .w_full()
                .flex_col()
                .gap(px(4.0))
                .child(launch_field_label("Command", "启动命令"))
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            input()
                                .test_id(&format!("agent-launch-command-{}", agent_key(kind)))
                                .label(move || {
                                    format!(
                                        "{} {}",
                                        tr("Command", "启动命令"),
                                        kind.display_name()
                                    )
                                })
                                .value(command)
                                .placeholder(move || kind.command().to_owned())
                                .auto_correct(false)
                                .auto_capitalize(AutoCapitalize::None)
                                .font_family("monospace")
                                .text_size(px(12.0))
                                .text_color(move || theme().foreground)
                                .flex_1()
                                .min_w(px(0.0))
                                .h(px(32.0))
                                .px(px(9.0))
                                .rounded(px(7.0))
                                .bg(move || theme().background)
                                .border_1()
                                .border_color(move || theme().border)
                                .focus(|s| s.border_color(move || theme().primary))
                                .on_change(move |value: &str| {
                                    store.set_agent_launch_command(kind, value.to_owned());
                                }),
                        )
                        .child(when(
                            command_overridden,
                            move || {
                                reset_button(
                                    format!("agent-launch-command-reset-{}", agent_key(kind)),
                                    SharedString::from(format!(
                                        "{} {}",
                                        tr("Reset", "重置"),
                                        tr("Command", "启动命令")
                                    )),
                                    move || store.set_agent_launch_command(kind, String::new()),
                                )
                            },
                        )),
                ),
        )
        .child(when(
            move || available() && !effort_options().is_empty(),
            move || effort_field(store, kind, effort_options),
        ))
        .child(when(available, move || {
            view()
                .w_full()
                .flex_col()
                .gap(px(4.0))
                .child(launch_field_label("Arguments", "启动参数"))
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            input()
                                .test_id(&format!("agent-launch-args-{}", agent_key(kind)))
                                .label(move || {
                                    format!(
                                        "{} {}",
                                        tr("Arguments", "启动参数"),
                                        kind.display_name()
                                    )
                                })
                                .value(arguments)
                                .placeholder(move || {
                                    tr("No extra arguments", "无额外参数").to_owned()
                                })
                                .auto_correct(false)
                                .auto_capitalize(AutoCapitalize::None)
                                .font_family("monospace")
                                .text_size(px(12.0))
                                .text_color(move || theme().foreground)
                                .flex_1()
                                .min_w(px(0.0))
                                .h(px(32.0))
                                .px(px(9.0))
                                .rounded(px(7.0))
                                .bg(move || theme().background)
                                .border_1()
                                .border_color(move || theme().border)
                                .focus(|s| s.border_color(move || theme().primary))
                                .on_change(move |value: &str| {
                                    store.set_agent_launch_arguments(kind, value.to_owned());
                                }),
                        )
                        .child(when(arguments_overridden, move || {
                            reset_button(
                                format!("agent-launch-args-reset-{}", agent_key(kind)),
                                SharedString::from(format!(
                                    "{} {}",
                                    tr("Reset", "重置"),
                                    tr("Arguments", "启动参数")
                                )),
                                move || store.set_agent_launch_arguments(kind, String::new()),
                            )
                        })),
                )
        }))
        .child(when(available, move || {
            view()
                .w_full()
                .flex_col()
                .gap(px(4.0))
                .child(launch_field_label("Environment", "环境变量"))
                .child(
                    view()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            input()
                                .test_id(&format!("agent-launch-env-{}", agent_key(kind)))
                                .label(move || {
                                    format!(
                                        "{} {}",
                                        tr("Environment", "环境变量"),
                                        kind.display_name()
                                    )
                                })
                                .value(env)
                                .placeholder(move || {
                                    tr("No environment override", "无环境变量覆盖").to_owned()
                                })
                                .auto_correct(false)
                                .auto_capitalize(AutoCapitalize::None)
                                .font_family("monospace")
                                .text_size(px(12.0))
                                .text_color(move || theme().foreground)
                                .flex_1()
                                .min_w(px(0.0))
                                .h(px(32.0))
                                .px(px(9.0))
                                .rounded(px(7.0))
                                .bg(move || theme().background)
                                .border_1()
                                .border_color(move || theme().border)
                                .focus(|s| s.border_color(move || theme().primary))
                                .on_change(move |value: &str| {
                                    store.set_agent_launch_env(kind, value.to_owned());
                                }),
                        )
                        .child(when(env_overridden, move || {
                            reset_button(
                                format!("agent-launch-env-reset-{}", agent_key(kind)),
                                SharedString::from(format!(
                                    "{} {}",
                                    tr("Reset", "重置"),
                                    tr("Environment", "环境变量")
                                )),
                                move || store.set_agent_launch_env(kind, String::new()),
                            )
                        })),
                )
        }))
        .child(
            text(move || {
                if available() {
                    tr(
                        "Customize the executable, launch arguments, environment and thinking level.",
                        "自定义可执行文件、启动参数、环境变量和思考程度。",
                    )
                } else {
                    tr(
                        "If this agent isn't on PATH, enter its full executable path above.",
                        "如果该智能体不在 PATH 中，请在上方填写完整可执行文件路径。",
                    )
                }
            })
            .text_size(px(11.0))
            .text_color(move || theme().muted_foreground),
        )
}

fn effort_field(
    store: Store,
    kind: ProviderKind,
    options: impl Fn() -> Vec<crate::agent::events::EffortOption> + Copy + 'static,
) -> impl IntoElement {
    let open = signal(false);
    let launches = store.agent_launch_signal();
    let current = move || {
        launches
            .get()
            .get(&kind)
            .map(|config| config.effort.clone())
            .unwrap_or_default()
    };
    let selected = move || {
        let value = current();
        if value.is_empty() {
            LAUNCH_EFFORT_DEFAULT.to_owned()
        } else {
            value
        }
    };
    let current_label = move || {
        let value = current();
        if value.is_empty() {
            tr("Default", "默认").to_owned()
        } else {
            effort_label(&value)
        }
    };
    let overridden = move || !current().trim().is_empty();
    let picker = select()
        .w_full()
        .items(move || {
            let mut items = vec![SelectItem::new(
                LAUNCH_EFFORT_DEFAULT,
                tr("Default", "默认"),
            )];
            items.extend(options().into_iter().map(|option| {
                SelectItem::new(option.id.clone(), effort_label(&option.id))
            }));
            items
        })
        .value(move || Some(SharedString::from(selected())))
        .open(move || Some(open.get()))
        .on_open_change(move |event: &SelectEvent| {
            if let SelectEvent::OpenChange(next, _) = event {
                open.set(*next);
            }
        })
        .on_change(move |value: &Option<SharedString>| {
            let next = match value.as_deref() {
                Some(LAUNCH_EFFORT_DEFAULT) | None => String::new(),
                Some(id) => id.to_owned(),
            };
            store.set_agent_launch_effort(kind, next);
        })
        .accessibility_label(move || {
            Some(SharedString::from(format!(
                "{} {}: {}",
                tr("Thinking level", "思考程度"),
                kind.display_name(),
                current_label()
            )))
        })
        .item_class("rounded-[6px] focus:bg-accent")
        .popup_style(|s| {
            s.p(px(4.0))
                .rounded(px(10.0))
                .min_w(px(180.0))
                .border_1()
                .border_color(theme().border.opacity(0.45))
                .bg(theme().card.opacity(0.96))
        })
        .render_item(move |entry: &SelectEntry| {
            let value = entry.value.as_ref().to_string();
            let title = entry.title.clone();
            let option_id = if value == LAUNCH_EFFORT_DEFAULT || value.is_empty() {
                "default".to_owned()
            } else {
                value.clone()
            };
            let is_selected = selected() == value;
            view()
                .test_id(&format!(
                    "agent-launch-effort-option-{}-{}",
                    agent_key(kind),
                    option_id
                ))
                .w_full()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .px(px(9.0))
                .py(px(7.0))
                .rounded(px(6.0))
                .bg(move || {
                    if is_selected {
                        theme().secondary
                    } else {
                        AdaptiveColor::TRANSPARENT
                    }
                })
                .child(
                    text(move || title.clone())
                        .text_size(px(12.5))
                        .text_color(move || theme().foreground),
                )
                .child(
                    text(move || if is_selected { "✓" } else { "" })
                        .text_size(px(11.5))
                        .text_color(move || theme().primary),
                )
                .into_element()
        })
        .trigger(
            view()
                .test_id(&format!("agent-launch-effort-{}", agent_key(kind)))
                .w_full()
                .h(px(32.0))
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .px(px(9.0))
                .rounded(px(7.0))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().background)
                .hover(|s| s.bg(move || theme().muted.opacity(0.55)))
                .transition_colors()
                .active(|s| s.opacity(0.75))
                .cursor_pointer()
                .child(
                    text(move || current_label())
                        .text_size(px(12.0))
                        .text_color(move || theme().foreground),
                )
                .child(
                    text(move || if open.get() { "▴" } else { "▾" })
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground),
                ),
        );
    view()
        .w_full()
        .flex_col()
        .gap(px(4.0))
        .child(launch_field_label("Thinking level", "思考程度"))
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .child(view().flex_1().min_w(px(0.0)).child(picker))
                .child(when(overridden, move || {
                    reset_button(
                        format!("agent-launch-effort-reset-{}", agent_key(kind)),
                        SharedString::from(format!(
                            "{} {}",
                            tr("Reset", "重置"),
                            tr("Thinking level", "思考程度")
                        )),
                        move || store.set_agent_launch_effort(kind, String::new()),
                    )
                })),
        )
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
