//! Defaults and local agent management. A rescan updates each provider in place,
//! without discarding focus or the open state of an inline launch editor.

use super::*;
use crate::agent::events::PermissionMode;
use crate::agent::provider::{self, LaunchConfig};
use crate::state::{InstallError, InstallPhase, can_install};

mod install;
use crate::ui::pickers::{AgentModelSource, EffortMenuState, PickerFieldIds, PickerPresentation};
use install::{guide_button, install_action, install_feedback, install_spinner};
use nsh_base::collapsible;

const CHEVRON_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m9 6 6 6-6 6"/></svg>"#;
const REFRESH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M21 10a9 9 0 0 0-15-5L3 8m0-5v5h5m-5 6a9 9 0 0 0 15 5l3-3m0 5v-5h-5"/></svg>"#;
const DEFAULT: &str = "__default__";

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
            let kind = default.get();
            store.ensure_agent_models_loaded(kind);
            if let Some(model) = store.default_model_for(kind) {
                store.ensure_agent_model_efforts_loaded(kind, &model);
            }
        }
    });
    view()
        .w_full()
        .pt_6()
        .child(section_title("New sessions", "新会话"))
        .child(
            view()
                .mt(px(10.0))
                .gap_3()
                .flex_col()
                .opacity(move || if has_agent.get() { 1.0_f32 } else { 0.55 })
                .child(default_field(
                    "Default configuration",
                    "默认配置",
                    default_config_select(store, has_agent, default),
                ))
                .child(default_field(
                    "Default permissions",
                    "默认权限方式",
                    default_permission_select(store, has_agent, default),
                ))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(view().w(px(132.0)).child(field_label("Reuse last selection", "沿用上次选择")))
                        .child(
                            view()
                                .flex_1()
                                .min_w_0()
                                .flex_row()
                                .items_center()
                                .gap_3()
                                .child(
                                    text(move || {
                                        tr(
                                            "New sessions reuse the last agent, model and permissions chosen in this workspace, then the last choice overall. Turn off to always use the defaults above.",
                                            "新会话沿用此工作区上次选择的智能体、模型与权限，其次沿用全局上次选择。关闭后将始终使用上方默认配置。",
                                        )
                                    })
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(13.0))
                                    .line_height(px(19.0))
                                    .text_color(move || theme().muted_foreground),
                                )
                                .child(switch_control(
                                    "setting-remember-last-used",
                                    move || store.remember_last_used_signal().get(),
                                    move |next: &bool| store.set_remember_last_used(*next),
                                    move || {
                                        Some(
                                            tr("Reuse last selection", "沿用上次选择").into(),
                                        )
                                    },
                                )),
                        ),
                ),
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
        .child(view().w(px(132.0)).child(field_label(en, zh)))
        .child(view().flex_1().min_w_0().child(picker))
}

#[derive(Clone, Copy)]
struct DefaultsSource {
    store: Store,
}

impl AgentModelSource for DefaultsSource {
    fn store(self) -> Store {
        self.store
    }

    fn agent(self) -> ProviderKind {
        self.store.effective_default_agent()
    }

    fn model(self) -> Option<ModelInfo> {
        let kind = self.agent();
        self.store.default_model_for(kind)
    }

    fn models_for(self, kind: ProviderKind) -> Vec<ModelInfo> {
        self.store.agent_model_catalog(kind).models
    }

    fn models_loaded(self, kind: ProviderKind) -> bool {
        self.store.agent_model_catalog(kind).loaded
    }

    fn models_loading(self, kind: ProviderKind) -> bool {
        self.store.agent_model_catalog(kind).loading
    }

    fn select_agent(self, kind: ProviderKind) -> bool {
        self.store.set_default_agent(kind);
        true
    }

    fn select_model(self, kind: ProviderKind, model: Option<ModelInfo>) -> bool {
        if self.agent() != kind {
            self.store.set_default_agent(kind);
        }
        self.store.set_default_model(kind, model);
        true
    }

    fn ensure_models(self, kind: ProviderKind) {
        self.store.ensure_agent_models_loaded(kind);
    }

    fn effort_menu_state(self, kind: ProviderKind, model: &ModelInfo) -> EffortMenuState {
        defaults_effort_menu_state(self.store, kind, model)
    }

    fn effort_summary(self, kind: ProviderKind, model: &ModelInfo) -> Option<String> {
        let state = self.effort_menu_state(kind, model);
        if matches!(state, EffortMenuState::Unavailable) {
            return None;
        }
        let Some(current) = self.store.agent_default_effort(kind) else {
            return Some(tr("Default", "默认").to_owned());
        };
        match state {
            EffortMenuState::Ready { options, .. } => options
                .iter()
                .find(|option| option.id == current)
                .map(|option| effort_label(&current, Some(&option.label)))
                .or_else(|| Some(tr("Default", "默认").to_owned())),
            _ => Some(effort_label(&current, None)),
        }
    }

    fn effort_selected(self, kind: ProviderKind, model: &ModelInfo, value: Option<&str>) -> bool {
        let stored = self.store.agent_default_effort(kind);
        let effective = match self.effort_menu_state(kind, model) {
            EffortMenuState::Ready { options, .. } => {
                stored.filter(|id| options.iter().any(|option| option.id == *id))
            }
            _ => stored,
        };
        effective.as_deref() == value
    }

    fn prepare_effort(self, kind: ProviderKind, model: &ModelInfo) {
        if matches!(
            self.effort_menu_state(kind, model),
            EffortMenuState::Loading
        ) && let Some(target) = defaults_effort_model(self.store, kind, model)
        {
            self.store.ensure_agent_model_efforts_loaded(kind, &target);
        }
    }

    fn choose_effort(self, kind: ProviderKind, model: &ModelInfo, value: Option<String>) -> bool {
        let store = self.store;
        if self.agent() != kind {
            store.set_default_agent(kind);
        }
        if model.id.is_empty() {
            store.set_default_model(kind, None);
        } else {
            let target = defaults_effort_model(store, kind, model).unwrap_or_else(|| model.clone());
            store.set_default_model(kind, Some(target));
        }
        store.set_agent_launch_effort(kind, value.unwrap_or_default());
        true
    }
}

fn defaults_effort_model(store: Store, kind: ProviderKind, model: &ModelInfo) -> Option<ModelInfo> {
    if !model.id.is_empty() {
        return Some(model.clone());
    }
    let catalog = store.agent_model_catalog(kind);
    if let Some(configured) = store.default_model_for(kind) {
        return Some(
            catalog
                .models
                .iter()
                .find(|option| configured.same_model(option))
                .cloned()
                .unwrap_or(configured),
        );
    }
    catalog
        .models
        .iter()
        .find(|option| option.is_default)
        .cloned()
        .or_else(|| catalog.models.first().cloned())
}

fn defaults_effort_menu_state(
    store: Store,
    kind: ProviderKind,
    model: &ModelInfo,
) -> EffortMenuState {
    let resolved = defaults_effort_model(store, kind, model);
    let catalog = store.agent_model_catalog(kind);
    if kind == ProviderKind::Codex {
        let options = store.agent_model_effort_options(kind, resolved.as_ref());
        if options.is_empty() {
            return if !catalog.loaded && resolved.is_none() {
                EffortMenuState::Loading
            } else {
                EffortMenuState::Unavailable
            };
        }
        return EffortMenuState::Ready {
            options,
            allow_default: true,
        };
    }
    if provider::provider(kind).effort_tracks_model_config() {
        if let Some(resolved) = resolved.as_ref() {
            if !resolved.reasoning_efforts.is_empty() {
                return EffortMenuState::Ready {
                    options: resolved.reasoning_efforts.clone(),
                    allow_default: true,
                };
            }
            if let Some(entry) = catalog.model_efforts.get(&resolved.key()) {
                return match entry {
                    Some(options) if options.is_empty() => EffortMenuState::Unavailable,
                    Some(options) => EffortMenuState::Ready {
                        options: options.clone(),
                        allow_default: true,
                    },
                    None => EffortMenuState::Loading,
                };
            }
            if resolved.is_default && !catalog.efforts.is_empty() {
                return EffortMenuState::Ready {
                    options: catalog.efforts.clone(),
                    allow_default: true,
                };
            }
            if !catalog.models.is_empty() {
                return EffortMenuState::Loading;
            }
        }
        let options = store.agent_model_effort_options(kind, resolved.as_ref());
        if options.is_empty() {
            return if !catalog.loaded && resolved.is_none() {
                EffortMenuState::Loading
            } else {
                EffortMenuState::Unavailable
            };
        }
        return EffortMenuState::Ready {
            options,
            allow_default: true,
        };
    }
    let options = store.agent_model_effort_options(kind, resolved.as_ref());
    if options.is_empty() {
        return if !catalog.loaded && resolved.is_none() {
            EffortMenuState::Loading
        } else {
            EffortMenuState::Unavailable
        };
    }
    EffortMenuState::Ready {
        options,
        allow_default: true,
    }
}

fn default_config_select(
    store: Store,
    has_agent: Memo<bool>,
    default: Memo<ProviderKind>,
) -> impl IntoElement {
    let open = signal(false);
    let source = DefaultsSource { store };
    let kind = move || default.get();
    let trigger = select_trigger(
        "default-config-select",
        SelectTriggerTone::Outlined(SelectSize::Regular),
        true,
        move || open.get(),
        move || {
            if !has_agent.get() {
                return tr("None", "暂无可用").to_owned();
            }
            let kind = kind();
            let model = store
                .default_model_for(kind)
                .map(|model| model_label(&model))
                .unwrap_or_else(|| tr("Default model", "默认模型").to_owned());
            let effort = store
                .agent_default_effort(kind)
                .map(|effort| effort_label(&effort, None))
                .unwrap_or_else(|| tr("Default", "默认").to_owned());
            format!("{} · {} · {}", kind.display_name(), model, effort)
        },
        Some(
            when(
                move || has_agent.get(),
                move || {
                    view()
                        .text_color(move || theme().muted_foreground)
                        .child(dynamic(move || {
                            provider_icon_view(store.effective_default_agent(), 17.0).into_element()
                        }))
                },
            )
            .into_element(),
        ),
        move || theme().card_foreground,
    );
    crate::ui::pickers::agent_model_picker(
        source,
        open,
        trigger,
        PickerPresentation::settings_defaults(PickerFieldIds::new(
            "default-agent-",
            "default-model-option-",
            "default-model-default",
            Some("default-model-multiplier-"),
        )),
    )
}

fn default_permission_select(
    store: Store,
    has_agent: Memo<bool>,
    default: Memo<ProviderKind>,
) -> impl IntoElement {
    let open = signal(false);
    let kind = move || default.get();
    let modes = move || provider::provider(kind()).permission_modes().to_vec();
    let current = move || store.default_permission_mode_for(kind());
    let trigger = select_trigger(
        "default-permission-select",
        SelectTriggerTone::Outlined(SelectSize::Regular),
        true,
        move || open.get(),
        move || {
            if has_agent.get() && !modes().is_empty() {
                permission_mode_label(current())
            } else if has_agent.get() {
                tr("Not configurable", "不可配置").to_owned()
            } else {
                tr("None", "暂无可用").to_owned()
            }
        },
        Some(
            view()
                .text_color(move || match current() {
                    PermissionMode::FullAccess => theme().destructive,
                    _ => theme().muted_foreground,
                })
                .child(control_icon(SHIELD_ICON, 17.0))
                .into_element(),
        ),
        move || match current() {
            PermissionMode::FullAccess => theme().destructive,
            _ => theme().foreground,
        },
    );
    app_select(
        open,
        true,
        move || {
            modes()
                .into_iter()
                .map(|mode| SelectItem::new(mode.as_str(), permission_mode_label(mode)))
                .collect()
        },
        move || Some(current().as_str().to_owned().into()),
        move |next| {
            if let Some(mode) = next.as_deref().and_then(PermissionMode::from_name) {
                store.set_default_permission_mode(kind(), mode);
            }
        },
        |_| {},
        move || {
            Some(
                tr(
                    "Default Permission Mode for New Sessions",
                    "新会话默认权限方式",
                )
                .into(),
            )
        },
        move || tr("No permission modes available.", "暂无可选权限方式。").to_owned(),
        move |entry| {
            let value = entry.value.to_string();
            let Some(mode) = PermissionMode::from_name(&value) else {
                return OptionRow::new(
                    format!("default-permission-option-{value}"),
                    entry.title.to_string(),
                )
                .selected(move || current().as_str() == value)
                .into_element();
            };
            OptionRow::new(
                format!("default-permission-option-{}", mode.as_str()),
                permission_mode_label(mode),
            )
            .leading(control_icon(SHIELD_ICON, 17.0))
            .description(permission_mode_description(mode))
            .title_color(move || match mode {
                PermissionMode::FullAccess => theme().destructive,
                _ => theme().foreground,
            })
            .selected(move || current() == mode)
            .into_element()
        },
        trigger,
    )
    .disabled(move || !has_agent.get() || modes().is_empty())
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
    let open = signal(false);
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
                                        format!("{source} → {}", install::command_path(kind))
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
