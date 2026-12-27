//! Defaults and local agent management. A rescan updates each provider in place,
//! without discarding focus or the open state of an inline launch editor.

use super::*;
use crate::agent::provider::LaunchConfig;
use nsh_base::collapsible;

const CHEVRON_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m9 6 6 6-6 6"/></svg>"#;
const REFRESH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M21 10a9 9 0 0 0-15-5L3 8m0-5v5h5m-5 6a9 9 0 0 0 15 5l3-3m0 5v-5h-5"/></svg>"#;
const DEFAULT: &str = "__default__";
const LOADING: &str = "__loading__";

pub(super) fn agents_tab(store: Store) -> impl IntoElement {
    let default = computed(move || store.effective_default_agent());
    effect(move || store.ensure_agent_models_loaded(default.get()));
    view()
        .w_full()
        .pt_6()
        .child(section_title("New sessions", "新会话"))
        .child(
            view()
                .mt(px(10.0))
                .flex_row()
                .gap_6()
                .items_center()
                .child(default_field(
                    "Default agent",
                    "默认智能体",
                    default_agent_select(store),
                ))
                .child(default_field(
                    "Default model",
                    "默认模型",
                    default_model_select(store),
                )),
        )
        .child(
            view()
                .mt(px(30.0))
                .mb(px(14.0))
                .flex_row()
                .items_center()
                .justify_between()
                .child(section_title("Local Agents", "本地智能体"))
                .child(action_button(
                    "agents-refresh",
                    move || tr("Rescan", "重新扫描"),
                    REFRESH_ICON,
                    106.0,
                    false,
                    move || store.refresh_agents(),
                )),
        )
        .child(each(
            store.agents_signal(),
            |status: &AgentStatus| status.kind.as_str(),
            move |status, _| agent_row(store, status),
        ))
}

fn default_field(en: &'static str, zh: &'static str, picker: impl IntoElement) -> impl IntoElement {
    view()
        .flex_1()
        .min_w_0()
        .flex_row()
        .items_center()
        .gap_2()
        .child(view().w(px(100.0)).child(field_label(en, zh)))
        .child(view().flex_1().min_w_0().child(picker))
}

fn default_agent_select(store: Store) -> impl IntoElement {
    let open = signal(false);
    app_select(
        open,
        true,
        move || {
            store.agents_signal().with(|agents| {
                agents
                    .iter()
                    .filter(|status| store.is_status_selectable(status))
                    .map(|status| SelectItem::new(status.kind.as_str(), status.kind.display_name()))
                    .collect()
            })
        },
        move || Some(store.effective_default_agent().as_str().into()),
        move |value| {
            if let Some(kind) = value.as_deref().and_then(ProviderKind::from_name) {
                store.set_default_agent(kind);
            }
        },
        |_| {},
        move || Some(tr("Default Agent for New Sessions", "新会话默认智能体").into()),
        move || {
            tr(
                "No agents available. Enable a detected agent first.",
                "没有可用的智能体。请先启用已检测到的智能体。",
            )
        },
        move |entry| {
            let Some(kind) = ProviderKind::from_name(&entry.value) else {
                return OptionRow::new(
                    format!("default-agent-option-{}", entry.index),
                    entry.title.to_string(),
                )
                .into_element();
            };
            OptionRow::new(
                format!("default-agent-{}", kind.as_str()),
                kind.display_name(),
            )
            .leading(agent_icon_tile(kind, 24.0))
            .description(kind.command())
            .selected(move || store.effective_default_agent() == kind)
            .into_element()
        },
        select_trigger(
            "default-agent-select",
            SelectTriggerTone::Outlined(SelectSize::Regular),
            true,
            move || open.get(),
            move || store.effective_default_agent().display_name().to_owned(),
            Some(
                view()
                    .text_color(move || theme().muted_foreground)
                    .child(dynamic(move || {
                        provider_icon_view(store.effective_default_agent(), 17.0).into_element()
                    }))
                    .into_element(),
            ),
            move || theme().card_foreground,
        ),
    )
}

fn default_model_select(store: Store) -> impl IntoElement {
    let open = signal(false);
    let current = move || store.default_model_for(store.effective_default_agent());
    let selected = computed(move || {
        let Some(current) = current() else {
            return DEFAULT.to_owned();
        };
        store
            .agent_model_catalog(store.effective_default_agent())
            .models
            .into_iter()
            .find(|option| current.same_model(option))
            .map(|option| option.key())
            .unwrap_or_else(|| current.key())
    });
    let label = move || match current() {
        Some(model) => model_label(&model),
        None => tr("Default", "默认"),
    };
    app_select(
        open,
        true,
        move || {
            let catalog = store.agent_model_catalog(store.effective_default_agent());
            let mut items = vec![SelectItem::new(DEFAULT, tr("Default", "默认"))];
            if catalog.loaded {
                items.extend(catalog.models.into_iter().map(|model| {
                    let title = match model
                        .provider
                        .as_deref()
                        .filter(|provider| !provider.is_empty())
                    {
                        Some(provider) => format!("{} ({provider})", model.name),
                        None => model.name.clone(),
                    };
                    SelectItem::new(model.key(), title)
                }));
            } else {
                items.push(
                    SelectItem::new(LOADING, tr("Loading models…", "正在加载模型…")).disabled(true),
                );
            }
            items
        },
        move || Some(selected.get().into()),
        move |value| {
            let kind = store.effective_default_agent();
            match value.as_deref() {
                Some(DEFAULT) => store.set_default_model(kind, None),
                Some(key) => {
                    if let Some(model) = store
                        .agent_model_catalog(kind)
                        .models
                        .into_iter()
                        .find(|m| m.key() == key)
                    {
                        store.set_default_model(kind, Some(model));
                    }
                }
                None => {}
            }
        },
        move |opened| {
            if opened {
                store.ensure_agent_models_loaded(store.effective_default_agent());
            }
        },
        move || Some(tr("Default Model for New Sessions", "新会话默认模型").into()),
        move || {
            tr(
                "No models available. Keep the provider default.",
                "暂无可用模型，将使用智能体默认模型。",
            )
        },
        move |entry: &SelectEntry| {
            let key = entry.value.to_string();
            let row = match key.as_str() {
                DEFAULT => OptionRow::new("default-model-default", tr("Default", "默认")),
                LOADING => OptionRow::new("default-model-loading", entry.title.to_string()),
                _ => {
                    let model = store
                        .agent_model_catalog(store.effective_default_agent())
                        .models
                        .into_iter()
                        .find(|m| m.key() == key);
                    let id = format!("default-model-option-{key}");
                    if let Some(model) = model {
                        let row = OptionRow::new(id, model.name);
                        match model.credit_multiplier {
                            Some(multiplier) => row.badge_with_test_id(
                                format!("default-model-multiplier-{key}"),
                                multiplier,
                            ),
                            None => row,
                        }
                    } else {
                        OptionRow::new(id, entry.title.to_string())
                    }
                }
            };
            row.selected(move || selected.with(|current| current == &key))
                .into_element()
        },
        select_trigger(
            "default-model-select",
            SelectTriggerTone::Outlined(SelectSize::Regular),
            true,
            move || open.get(),
            label,
            None,
            move || theme().card_foreground,
        ),
    )
}

fn model_label(model: &ModelInfo) -> String {
    match &model.credit_multiplier {
        Some(multiplier) => format!("{} · {multiplier}", model.name),
        None => model.name.clone(),
    }
}

fn agent_row(store: Store, status: ReadSignal<AgentStatus>) -> impl IntoElement {
    let kind = status.get_untracked().kind;
    let key = kind.as_str();
    let config = computed(move || {
        store
            .agent_launch_signal()
            .with(|launches| launches.get(&kind).cloned().unwrap_or_default())
    });
    let custom = move || config.with(LaunchConfig::has_command);
    let available = move || status.with(|s| s.installed) || custom();
    let enabled = move || available() && status.with(|s| s.enabled);
    let open = signal(config.with_untracked(LaunchConfig::is_configured));
    effect(move || {
        if open.get() && available() {
            store.ensure_agent_models_loaded(kind);
        }
    });
    let angle = animated_value(0.0);
    effect(move || {
        let target = if open.get() { 90.0 } else { 0.0 };
        if reduce_motion() {
            angle.set(target);
        } else {
            let _ = angle.timing(target, 140.0, Easing::EaseOut);
        }
    });
    let toggle = move || open.update(|expanded| *expanded = !*expanded);
    let chevron_side = ControlSize::Md.icon_side();
    let switch_inset = chevron_side + 24.0;
    let label = move || {
        format!(
            "{} {}",
            if open.get() {
                tr("Hide", "收起")
            } else {
                tr("Show", "展开")
            },
            kind.display_name()
        )
    };
    view()
        .test_id(&format!("agent-row-{key}"))
        .w_full()
        .border_t_1()
        .border_t_color(move || theme().border)
        .child(
            collapsible()
                .open(open)
                .reveal(true)
                .content(dynamic(move || {
                    launch_panel(store, kind, status, config, available).into_element()
                }))
                .child(
                    view()
                        .test_id(&format!("agent-header-{key}"))
                        .relative()
                        .w_full()
                        .flex_row()
                        .items_center()
                        .rounded_lg()
                        .hover(|s| s.bg(move || theme().muted))
                        .transition_colors()
                        .duration(feedback_ms)
                        .child(
                            nsh_base::button()
                                .test_id(&format!("agent-launch-{key}"))
                                .accessibility_label(move || Some(label().into()))
                                .expanded(move || Some(open.get()))
                                .on_press(toggle)
                                .min_h(px(43.0))
                                .w_full()
                                .pr(px(switch_inset + crate::ui::controls::SWITCH_WIDTH))
                                .flex_row()
                                .items_center()
                                .rounded_lg()
                                .text_color(move || theme().foreground)
                                .active(|s| s.bg(move || theme().accent))
                                .focus_visible(|s| {
                                    s.outline(px(2.0)).outline_color(move || theme().ring)
                                })
                                .transition_colors()
                                .duration(feedback_ms)
                                .child(
                                    view()
                                        .w(relative(0.56))
                                        .flex_row()
                                        .items_center()
                                        .pr_3()
                                        .gap_3()
                                        .child(
                                            view()
                                                .w_7()
                                                .items_center()
                                                .child(provider_icon_view(kind, 19.0)),
                                        )
                                        .child(
                                            text(kind.display_name())
                                                .text_sm()
                                                .font_weight(FontWeight::MEDIUM),
                                        )
                                        .child(when(
                                            move || status.with(|s| s.version.is_some()),
                                            move || {
                                                text(move || {
                                                    status.with(|s| {
                                                        s.version.clone().unwrap_or_default()
                                                    })
                                                })
                                                .test_id(&format!("agent-version-{key}"))
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_xs()
                                                .text_color(move || theme().muted_foreground)
                                            },
                                        )),
                                )
                                .child(
                                    text(move || {
                                        if !available() {
                                            tr("Not detected", "未检测")
                                        } else if !enabled() {
                                            tr("Disabled", "已停用")
                                        } else if custom() {
                                            tr("Custom", "自定义")
                                        } else {
                                            tr("Detected", "已检测")
                                        }
                                    })
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(13.0))
                                    .text_color(move || {
                                        if enabled() {
                                            palette::success_color()
                                        } else {
                                            theme().muted_foreground
                                        }
                                    }),
                                )
                                .child(
                                    view()
                                        .test_id(&format!("agent-chevron-{key}"))
                                        .absolute()
                                        .right_0()
                                        .size(px(chevron_side))
                                        .items_center()
                                        .justify_center()
                                        .text_color(move || theme().muted_foreground)
                                        .bind_rotate(&angle)
                                        .child(control_icon(CHEVRON_ICON, 15.0)),
                                ),
                        )
                        // The switch sits over its reserved slot, outside the disclosure's
                        // accessibility tree. Only its own bounds intercept row presses.
                        .child(
                            switch_control(
                                &format!("agent-toggle-{key}"),
                                enabled,
                                move |next: &bool| {
                                    if available() && *next != enabled() {
                                        store.set_agent_enabled(kind, *next);
                                    }
                                },
                                move || {
                                    Some(
                                        format!(
                                            "{} {}",
                                            if enabled() {
                                                tr("Disable", "停用")
                                            } else {
                                                tr("Enable", "启用")
                                            },
                                            kind.display_name()
                                        )
                                        .into(),
                                    )
                                },
                            )
                            .absolute()
                            .right(px(switch_inset))
                            .disabled(move || !available())
                            .disabled_style(|s| s.opacity(0.5)),
                        ),
                ),
        )
}

#[derive(Clone, Copy)]
enum LaunchField {
    Command,
    Arguments,
    Environment,
    Effort,
}

impl LaunchField {
    fn id(self) -> &'static str {
        match self {
            Self::Command => "command",
            Self::Arguments => "args",
            Self::Environment => "env",
            Self::Effort => "effort",
        }
    }

    fn label(self) -> String {
        match self {
            Self::Command => tr("Command", "启动命令"),
            Self::Arguments => tr("Arguments", "启动参数"),
            Self::Environment => tr("Environment", "环境变量"),
            Self::Effort => tr("Thinking level", "思考程度"),
        }
    }

    fn value(self, config: &LaunchConfig) -> &str {
        match self {
            Self::Command => &config.command,
            Self::Arguments => &config.arguments,
            Self::Environment => &config.env,
            Self::Effort => &config.effort,
        }
    }

    fn update(self, store: Store, kind: ProviderKind, next: String) {
        match self {
            Self::Command => store.set_agent_launch_command(kind, next),
            Self::Arguments => store.set_agent_launch_arguments(kind, next),
            Self::Environment => store.set_agent_launch_env(kind, next),
            Self::Effort => store.set_agent_launch_effort(kind, next),
        }
    }
}

fn launch_panel(
    store: Store,
    kind: ProviderKind,
    status: ReadSignal<AgentStatus>,
    config: Memo<LaunchConfig>,
    available: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    let field = move |field: LaunchField| {
        let key = kind.as_str();
        let id = format!("agent-launch-{}-{key}", field.id());
        let value = move || config.with(|c| field.value(c).to_owned());
        let editor = match field {
            LaunchField::Effort => effort_select(store, kind, value, &id).into_element(),
            _ => settings_input(&id, move || {
                format!("{} {}", field.label(), kind.display_name())
            })
            .font_family("monospace")
            .h_9()
            .value(value)
            .placeholder(move || match field {
                LaunchField::Command => status
                    .with(|s| s.path.clone())
                    .unwrap_or_else(|| kind.command().to_owned()),
                LaunchField::Arguments => tr("No extra arguments", "无额外参数"),
                LaunchField::Environment => tr("No environment override", "无环境变量覆盖"),
                LaunchField::Effort => unreachable!(),
            })
            .on_change(move |next: &str| field.update(store, kind, next.to_owned()))
            .into_element(),
        };
        view()
            .w_full()
            .flex_row()
            .items_center()
            .gap_3()
            .child(
                text(move || field.label())
                    .w_32()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(move || theme().foreground),
            )
            .child(view().flex_1().min_w_0().child(editor))
            .child(view().w(px(62.0)).items_end().child(when(
                move || config.with(|c| !field.value(c).trim().is_empty()),
                move || {
                    Button::tr("Reset", "重置")
                        .tone(ButtonTone::Ghost)
                        .test_id(format!("agent-launch-{}-reset-{key}", field.id()))
                        .accessibility_label(move || {
                            format!(
                                "{} {} {}",
                                tr("Reset", "重置"),
                                kind.display_name(),
                                field.label()
                            )
                        })
                        .on_press(move || field.update(store, kind, String::new()))
                        .into_element()
                },
            )))
    };
    view()
        .w_full()
        .mt(px(2.0))
        .mb(px(9.0))
        .px_5()
        .py_5()
        .gap(px(18.0))
        .bg(palette::settings_nav_bg)
        .rounded(px(13.0))
        .child(field(LaunchField::Command))
        .child(when(available, move || field(LaunchField::Arguments)))
        .child(when(available, move || field(LaunchField::Environment)))
        .child(when(
            move || available() && !store.agent_launch_effort_options(kind).is_empty(),
            move || field(LaunchField::Effort),
        ))
        .child(when(
            move || !available(),
            move || {
                section_description(
                    "If this agent isn't on PATH, enter its full executable path above.",
                    "如果该智能体不在 PATH 中，请在上方填写完整可执行文件路径。",
                )
            },
        ))
}

fn effort_select<F: Fn() -> String + Copy + 'static>(
    store: Store,
    kind: ProviderKind,
    value: F,
    id: &str,
) -> impl IntoElement + use<F> {
    let open = signal(false);
    let selected = move || {
        let current = value();
        if current.is_empty() {
            DEFAULT.to_owned()
        } else {
            current
        }
    };
    let label = move || {
        let current = value();
        if current.is_empty() {
            tr("Default", "默认")
        } else {
            effort_label(&current, None)
        }
    };
    app_select(
        open,
        true,
        move || {
            let mut items = vec![SelectItem::new(DEFAULT, tr("Default", "默认"))];
            items.extend(
                store
                    .agent_launch_effort_options(kind)
                    .into_iter()
                    .map(|option| {
                        SelectItem::new(option.id.clone(), effort_label(&option.id, None))
                    }),
            );
            items
        },
        move || Some(selected().into()),
        move |next| {
            let level = match next.as_deref() {
                Some(DEFAULT) | None => String::new(),
                Some(id) => id.to_owned(),
            };
            store.set_agent_launch_effort(kind, level);
        },
        |_| {},
        move || {
            Some(
                format!(
                    "{} {}: {}",
                    tr("Thinking level", "思考程度"),
                    kind.display_name(),
                    label()
                )
                .into(),
            )
        },
        move || tr("No thinking levels available.", "暂无可选思考程度。"),
        move |entry| {
            let key = entry.value.to_string();
            let option = if key == DEFAULT || key.is_empty() {
                "default"
            } else {
                &key
            };
            OptionRow::new(
                format!("agent-launch-effort-option-{}-{option}", kind.as_str()),
                entry.title.to_string(),
            )
            .selected(move || selected() == key)
            .into_element()
        },
        select_trigger(
            id,
            SelectTriggerTone::Outlined(SelectSize::Regular),
            true,
            move || open.get(),
            label,
            None,
            move || theme().foreground,
        ),
    )
}
