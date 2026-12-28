//! Defaults and local agent management. A rescan updates each provider in place,
//! without discarding focus or the open state of an inline launch editor.

use super::*;
use crate::agent::provider::LaunchConfig;
use crate::state::{InstallError, InstallPhase, can_install};

mod install;
use install::{guide_button, install_action, install_feedback, install_spinner};
use nsh_base::collapsible;

const CHEVRON_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m9 6 6 6-6 6"/></svg>"#;
const REFRESH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M21 10a9 9 0 0 0-15-5L3 8m0-5v5h5m-5 6a9 9 0 0 0 15 5l3-3m0 5v-5h-5"/></svg>"#;
const DEFAULT: &str = "__default__";
const LOADING: &str = "__loading__";

pub(super) fn agents_tab(store: Store) -> impl IntoElement {
    let default = computed(move || store.effective_default_agent());
    let has_agent = computed(move || {
        store
            .agents_signal()
            .with(|list| list.iter().any(|s| store.is_status_selectable(s)))
    });
    let has_command = computed(move || {
        store
            .agents_signal()
            .with(|list| list.iter().any(|s| store.has_agent_command(s)))
    });
    let show_hint = move || {
        !has_agent.get()
            || store
                .agents_signal()
                .with(|list| list.iter().any(|s| !store.has_agent_command(s)))
    };
    effect(move || {
        if has_agent.get() {
            store.ensure_agent_models_loaded(default.get());
        }
    });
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
                .opacity(move || if has_agent.get() { 1.0_f32 } else { 0.55 })
                .child(default_field(
                    "Default agent",
                    "默认智能体",
                    default_agent_select(store, has_agent),
                ))
                .child(default_field(
                    "Default model",
                    "默认模型",
                    default_model_select(store, has_agent),
                )),
        )
        .child(
            view()
                .mt(px(30.0))
                .mb_2()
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
        .child(when(
            show_hint,
            move || {
                text(move || {
                    if !has_command.get() {
                        tr(
                            "No local agents detected. Install one to start a session, or expand a row to set an existing command.",
                            "尚未检测到本地智能体。安装一个即可开始新会话，或展开对应行填写已有的启动命令。",
                        )
                    } else if !has_agent.get() {
                        tr("Enable an agent below to start a session.", "请先启用一个智能体，再开始新会话。")
                    } else {
                        tr(
                            "New installs are enabled automatically. Already installed? Expand a row to set the command.",
                            "首次安装后自动启用。已安装但未检测到？展开对应行，填写启动命令。",
                        )
                    }
                })
                .test_id("agents-install-hint")
                .text_size(px(13.0))
                .line_height(px(19.0))
                .mb_3()
                .text_color(move || theme().muted_foreground)
            },
        ))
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

fn default_agent_select(store: Store, has_agent: Memo<bool>) -> impl IntoElement {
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
        move || {
            has_agent
                .get()
                .then(|| store.effective_default_agent().as_str().into())
        },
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
            move || {
                if has_agent.get() {
                    store.effective_default_agent().display_name().to_owned()
                } else {
                    tr("None", "暂无可用")
                }
            },
            Some(
                when(
                    move || has_agent.get(),
                    move || {
                        view()
                            .text_color(move || theme().muted_foreground)
                            .child(dynamic(move || {
                                provider_icon_view(store.effective_default_agent(), 17.0)
                                    .into_element()
                            }))
                    },
                )
                .into_element(),
            ),
            move || theme().card_foreground,
        ),
    )
    .disabled(move || !has_agent.get())
}

fn default_model_select(store: Store, has_agent: Memo<bool>) -> impl IntoElement {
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
            move || {
                if has_agent.get() {
                    label()
                } else {
                    tr("None", "暂无可用")
                }
            },
            None,
            move || theme().card_foreground,
        ),
    )
    .disabled(move || !has_agent.get())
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
    let phase = store.install_phase(kind);
    let busy = move || phase.get().busy();
    let status_label = move || match phase.get() {
        InstallPhase::Installing => tr("Installing…", "安装中…"),
        InstallPhase::Cancelling => tr("Cancelling…", "取消中…"),
        InstallPhase::Detecting => tr("Detecting…", "检测中…"),
        InstallPhase::Failed(InstallError::NotDetected | InstallError::Rescan) if !available() => {
            tr("Not verified", "待检测")
        }
        InstallPhase::Failed(_) if !available() => tr("Install failed", "安装失败"),
        _ if !available() => tr("Not detected", "未检测到"),
        _ if !enabled() => tr("Disabled", "已停用"),
        _ if custom() => tr("Custom", "自定义"),
        _ => tr("Detected", "已检测"),
    };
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
    let action_inset = chevron_side + 24.0;
    let label = move || {
        format!(
            "{} {}, {}",
            if open.get() {
                tr("Hide", "收起")
            } else {
                tr("Show", "展开")
            },
            kind.display_name(),
            status_label()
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
                                .pr(px(action_inset + 96.0))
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
                                        .w(relative(0.63))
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
                                .child(when(busy, install_spinner))
                                .child(
                                    text(status_label)
                                        .flex_1()
                                        .min_w_0()
                                        .role(AccessibilityRole::Status)
                                        .accessibility_live_region(|| nsh_core::LiveRegion::Polite)
                                        .text_size(px(13.0))
                                        .text_color(move || {
                                            if !available()
                                                && matches!(phase.get(), InstallPhase::Failed(_))
                                            {
                                                theme().destructive
                                            } else if enabled() && !busy() {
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
                        // Keep the trailing action outside the disclosure's hit target.
                        .child(
                            view().absolute().right(px(action_inset)).child(
                                when(
                                    move || available() && !busy(),
                                    move || {
                                        switch_control(
                                            &format!("agent-toggle-{key}"),
                                            enabled,
                                            move |next: &bool| {
                                                if available() && *next != enabled() {
                                                    store.set_agent_enabled(kind, *next);
                                                }
                                            },
                                            move || {
                                                let action = if enabled() {
                                                    tr("Disable", "停用")
                                                } else {
                                                    tr("Enable", "启用")
                                                };
                                                Some(
                                                    format!("{action} {}", kind.display_name())
                                                        .into(),
                                                )
                                            },
                                        )
                                    },
                                )
                                .otherwise(move || install_action(store, kind)),
                            ),
                        ),
                )
                .child(install_feedback(store, kind, available, custom)),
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
        .child(model_catalog_row(store, kind, available))
        .child(when(
            move || !available(),
            move || {
                view()
                    .w_full()
                    .gap_2()
                    .child(section_description(
                        "Already installed? Enter the full path to the executable above.",
                        "如果已安装，请在上方填写完整的可执行文件路径。",
                    ))
                    .child(when(
                        move || can_install(kind),
                        move || {
                            view()
                                .w_full()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .child(
                                    text(move || {
                                        let source = match kind.native_release() {
                                            Some(release) => release.source().to_owned(),
                                            None => format!(
                                                "npm · {}",
                                                kind.npm_package().unwrap_or_default()
                                            ),
                                        };
                                        format!("{source} → ~/.local/bin/{}", kind.command())
                                    })
                                    .flex_1()
                                    .min_w_0()
                                    .text_xs()
                                    .select_text()
                                    .text_color(move || theme().muted_foreground),
                                )
                                .child(when(
                                    move || {
                                        !matches!(
                                            store.install_phase(kind).get(),
                                            InstallPhase::Failed(_)
                                        )
                                    },
                                    move || guide_button(kind),
                                ))
                        },
                    ))
            },
        ))
}

fn model_catalog_row(
    store: Store,
    kind: ProviderKind,
    available: impl Fn() -> bool + Copy + 'static,
) -> impl IntoElement {
    let key = kind.as_str();
    let catalog = move || store.agent_model_catalog(kind);
    let status = move || {
        let entry = catalog();
        if entry.loading {
            tr("Refreshing models…", "正在刷新模型…").to_owned()
        } else if let Some(error) = entry.last_error.as_deref() {
            format!(
                "{} · {}: {error}",
                tr("Refresh failed", "刷新失败"),
                entry.models.len()
            )
        } else if entry.loaded {
            format!(
                "{} {}",
                entry.models.len(),
                tr("models available", "个可用模型")
            )
        } else {
            tr("Models not loaded", "模型尚未加载").to_owned()
        }
    };
    view()
        .w_full()
        .flex_row()
        .items_center()
        .gap_3()
        .child(
            text(move || tr("Model catalog", "模型列表"))
                .w_32()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().foreground),
        )
        .child(
            text(status)
                .test_id(&format!("agent-models-status-{key}"))
                .flex_1()
                .min_w_0()
                .truncate()
                .text_sm()
                .text_color(move || {
                    if catalog().last_error.is_some() {
                        theme().destructive
                    } else {
                        theme().muted_foreground
                    }
                }),
        )
        .child(when(available, {
            let loading = computed(move || catalog().loading);
            move || {
                let label = move || {
                    let action = if loading.get() {
                        tr("Refreshing models…", "正在刷新模型…")
                    } else {
                        tr("Refresh models", "刷新模型")
                    };
                    format!("{action} {}", kind.display_name())
                };
                view()
                    .flex_none()
                    .tooltip(
                        tooltip()
                            .placement(Placement::Top)
                            .offset(Points(6.0))
                            .child(
                                view()
                                    .px(px(9.0))
                                    .py(px(6.0))
                                    .rounded(px(8.0))
                                    .border_1()
                                    .border_color(move || theme().border.opacity(0.4))
                                    .bg(move || theme().card.opacity(0.96))
                                    .child(
                                        text(label)
                                            .text_size(px(13.0))
                                            .text_color(move || theme().foreground),
                                    ),
                            ),
                    )
                    .child(
                        IconButton::new(
                            format!("agent-models-refresh-{key}"),
                            label,
                            spinning_refresh_icon(move || loading.get(), 14.0),
                        )
                        .size(ControlSize::Sm)
                        .tone(IconButtonTone::Default)
                        .disabled(move || loading.get())
                        .on_press(move || store.refresh_agent_models(kind))
                        .into_element(),
                    )
            }
        }))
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
