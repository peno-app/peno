//! Composer selectors: combined agent/model/thinking picker and permission mode.

use super::*;
use crate::agent::events::PermissionMode;
use crate::ui::controls::{
    CHEVRON_DOWN_ICON, OptionRow, QUIET_TRIGGER_HEIGHT, QUIET_TRIGGER_RADIUS, SelectSize,
    SelectTriggerTone, agent_icon_tile, app_select, control_icon, quiet_trigger_bg,
    quiet_trigger_border, quiet_trigger_hover, select_trigger,
};
use crate::ui::labels::{permission_mode_description, permission_mode_label};

fn picker_heading(label_en: &'static str, label_zh: &'static str) -> impl IntoElement {
    text(move || tr(label_en, label_zh))
        .px(px(8.0))
        .pt(px(6.0))
        .pb(px(4.0))
        .text_size(px(11.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(move || theme().muted_foreground)
}

fn picker_divider() -> impl IntoElement {
    view()
        .w_full()
        .h(px(1.0))
        .my(px(6.0))
        .bg(move || theme().border.opacity(0.45))
}

fn session_config_label(session: SessionModel) -> String {
    let model = current_model_label(session);
    let effort = session.effort.with(|state| {
        if state.options.is_empty() {
            None
        } else {
            let label = selected_effort_label(state);
            if state.selected.is_none() && label == tr("Default", "默认") {
                None
            } else {
                Some(label)
            }
        }
    });
    match effort {
        Some(effort) => format!("{model} · {effort}"),
        None => model,
    }
}

/// One compact pill and popover replacing the separate agent, model and
/// thinking selectors.
pub(super) fn session_config_picker(
    store: Store,
    session: SessionModel,
    open: Signal<bool>,
) -> impl IntoElement {
    popover()
        .open(move || Some(open.get()))
        .on_open_change(move |event: &PopoverEvent| {
            if let PopoverEvent::OpenChange(next, _) = event {
                open.set(*next);
                if *next {
                    store.ensure_models_loaded(session.id);
                }
            }
        })
        .placement(Placement::Top)
        .align(Align::End)
        .offset(Points(8.0))
        .margin(Points(8.0))
        .test_id("session-config-popover")
        .trigger(session_config_trigger(session, open))
        .child(session_config_panel(store, session, open))
}

fn session_config_trigger(session: SessionModel, open: Signal<bool>) -> impl IntoElement {
    view()
        .test_id("session-config-picker")
        .h(px(QUIET_TRIGGER_HEIGHT))
        .min_w(px(0.0))
        .max_w(px(280.0))
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .px(px(10.0))
        .rounded(px(QUIET_TRIGGER_RADIUS))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(quiet_trigger_border(move || open.get()))
        .bg(quiet_trigger_bg(move || open.get()))
        .hover(quiet_trigger_hover(move || open.get()))
        .transition_colors()
        .active(|s| s.opacity(0.7))
        .cursor_pointer()
        .accessible(true)
        .label(move || {
            format!(
                "{}: {}, {}: {}, {}: {}",
                tr("Agent", "智能体"),
                session.meta.with(|meta| meta.provider.display_name()),
                tr("Model", "模型"),
                current_model_label(session),
                tr("Thinking", "思考程度"),
                selected_effort_label(&session.effort.get())
            )
        })
        .child(dynamic(move || {
            let kind = session.meta.with(|meta| meta.provider);
            svg(ImageSrc::svg_markup(provider_icon(kind)))
                .flex_none()
                .w(px(15.0))
                .h(px(15.0))
                .into_element()
        }))
        .child(
            text(move || session_config_label(session))
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(12.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().foreground)
                .truncate(),
        )
        .child(
            view()
                .flex_none()
                .text_color(move || theme().muted_foreground)
                .child(control_icon(CHEVRON_DOWN_ICON, 14.0)),
        )
}

fn session_config_panel(
    store: Store,
    session: SessionModel,
    open: Signal<bool>,
) -> impl IntoElement {
    let effort_visible = move || {
        session.effort.with(|state| !state.options.is_empty()) || !session.models_loaded.get()
    };
    view()
        .test_id("session-config-panel")
        .w(px(300.0))
        .p(px(8.0))
        .rounded(px(14.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.45))
        .bg(move || theme().card)
        .shadow_md()
        .flex_col()
        .child(
            scroll().w_full().max_h(px(420.0)).child(
                view()
                    .w_full()
                    .flex_col()
                    .child(when(
                        move || !session.meta.with(|meta| meta.started),
                        move || {
                            view()
                                .w_full()
                                .flex_col()
                                .child(
                                    view()
                                        .test_id("agent-section")
                                        .w_full()
                                        .flex_col()
                                        .child(picker_heading("Agent", "智能体"))
                                        .child(
                                            view()
                                                .w_full()
                                                .flex_col()
                                                .child(when(
                                                    move || {
                                                        store
                                                            .agents_signal()
                                                            .get()
                                                            .iter()
                                                            .any(|status| store.is_status_selectable(status))
                                                    },
                                                    move || {
                                                        each(
                                                            move || {
                                                                store
                                                                    .agents_signal()
                                                                    .get()
                                                                    .into_iter()
                                                                    .filter(|status| store.is_status_selectable(status))
                                                                    .map(|status| status.kind)
                                                                    .collect::<Vec<_>>()
                                                            },
                                                            |kind: &ProviderKind| *kind,
                                                            move |kind, _| {
                                                                agent_option(
                                                                    store, session, kind, open,
                                                                )
                                                            },
                                                        )
                                                    },
                                                ))
                                                .child(when(
                                                    move || {
                                                        !store
                                                            .agents_signal()
                                                            .get()
                                                            .iter()
                                                            .any(|status| store.is_status_selectable(status))
                                                    },
                                                    move || {
                                                        text(move || {
                                                            tr(
                                                                "No agents available. Check Settings.",
                                                                "没有可用的智能体，请检查设置。",
                                                            )
                                                        })
                                                        .px(px(8.0))
                                                        .py(px(8.0))
                                                        .text_size(px(12.0))
                                                        .text_color(move || theme().muted_foreground)
                                                    },
                                                )),
                                        )
                                )
                                .child(picker_divider())
                        },
                    ))
                    .child(picker_heading("Model", "模型"))
                    .child(
                        view()
                            .test_id("model-section")
                            .w_full()
                            .flex_col()
                            .child(
                                view()
                                    .w_full()
                                    .flex_col()
                                    .child(when(
                                        move || !session.models.get().is_empty(),
                                        move || {
                                            each(
                                                session.models,
                                                |model: &ModelInfo| model.key(),
                                                move |model, _| {
                                                    model_option(store, session, model, open)
                                                },
                                            )
                                        },
                                    ))
                                    .child(when(
                                        move || session.models.get().is_empty(),
                                        move || {
                                            text(move || {
                                                if session.models_loaded.get() {
                                                    tr("No models available", "暂无可用模型")
                                                } else {
                                                    tr("Loading models…", "正在加载模型…")
                                                }
                                            })
                                            .px(px(8.0))
                                            .py(px(8.0))
                                            .text_size(px(12.0))
                                            .text_color(move || theme().muted_foreground)
                                        },
                                    ))
                                    .child(when(
                                        move || {
                                            !session.models.get().is_empty()
                                                && store
                                                    .agent_models_signal()
                                                    .get()
                                                    .get(&session.meta.with(|m| m.provider))
                                                    .is_some_and(|catalog| catalog.loading)
                                        },
                                        move || {
                                            text(move || tr("Refreshing…", "正在刷新…"))
                                                .test_id("model-refreshing")
                                                .px(px(8.0))
                                                .py(px(6.0))
                                                .text_size(px(11.0))
                                                .text_color(move || theme().muted_foreground)
                                        },
                                    )),
                            ),
                    )
                    .child(when(effort_visible, move || {
                        view()
                            .w_full()
                            .flex_col()
                            .child(picker_divider())
                            .child(picker_heading("Thinking", "思考程度"))
                            .child(
                                view()
                                    .test_id("effort-section")
                                    .w_full()
                                    .flex_col()
                                    .child(
                                        view()
                                            .w_full()
                                            .flex_col()
                                            .child(when(
                                                move || {
                                                    session
                                                        .effort
                                                        .with(|state| !state.options.is_empty())
                                                },
                                                move || {
                                                    each(
                                                        move || {
                                                            let state = session.effort.get();
                                                            let mut choices = Vec::new();
                                                            if state.allow_default {
                                                                choices.push(EffortChoice {
                                                                    value: None,
                                                                    label: tr("Default", "默认")
                                                                        .to_owned(),
                                                                });
                                                            }
                                                            choices.extend(state.options.into_iter().map(
                                                                |option| EffortChoice {
                                                                    label: effort_label(
                                                                        &option.id,
                                                                        Some(&option.label),
                                                                    ),
                                                                    value: Some(option.id),
                                                                },
                                                            ));
                                                            choices
                                                        },
                                                        |choice: &EffortChoice| {
                                                            choice.value.clone()
                                                        },
                                                        move |choice, _| {
                                                            effort_option(
                                                                store, session, choice, open,
                                                            )
                                                        },
                                                    )
                                                },
                                            ))
                                            .child(when(
                                                move || {
                                                    session
                                                        .effort
                                                        .with(|state| state.options.is_empty())
                                                },
                                                move || {
                                                    text(move || {
                                                        if session.models_loaded.get() {
                                                            tr(
                                                                "No thinking effort options for this model",
                                                                "当前模型没有思考程度选项",
                                                            )
                                                        } else {
                                                            tr(
                                                                "Loading effort levels…",
                                                                "正在加载思考程度…",
                                                            )
                                                        }
                                                    })
                                                    .px(px(8.0))
                                                    .py(px(8.0))
                                                    .text_size(px(12.0))
                                                    .text_color(move || theme().muted_foreground)
                                                },
                                            )),
                                    ),
                            )
                    })),
            ),
        )
}

fn agent_test_id(kind: ProviderKind) -> &'static str {
    match kind {
        ProviderKind::Claude => "agent-option-claude",
        ProviderKind::Pi => "agent-option-pi",
        ProviderKind::Codex => "agent-option-codex",
        ProviderKind::Qoder => "agent-option-qoder",
        ProviderKind::CodeBuddy => "agent-option-codebuddy",
        ProviderKind::Antigravity => "agent-option-antigravity",
        ProviderKind::CommandCode => "agent-option-commandcode",
        ProviderKind::OpenCode => "agent-option-opencode",
    }
}

fn agent_option(
    store: Store,
    session: SessionModel,
    kind: ReadSignal<ProviderKind>,
    open: Signal<bool>,
) -> AnyElement {
    let initial = kind.get_untracked();
    OptionRow::new(agent_test_id(initial), initial.display_name())
        .leading(agent_icon_tile(initial, 22.0))
        .selected(move || session.meta.with(|meta| meta.provider == kind.get()))
        .on_press(move || {
            store.set_session_provider(session.id, kind.get_untracked());
            open.set(false);
        })
        .into_element()
}

pub(super) fn permission_select(
    store: Store,
    session: SessionModel,
    open: Signal<bool>,
) -> impl IntoElement {
    app_select(
        open,
        false,
        move || {
            session
                .permission_modes
                .with(|modes| {
                    modes
                        .iter()
                        .copied()
                        .map(|mode| SelectItem::new(mode.as_str(), permission_mode_label(mode)))
                        .collect::<Vec<_>>()
                })
        },
        move || {
            Some(SharedString::from(
                session.meta.with(|meta| meta.permission_mode.as_str()),
            ))
        },
        move |value: &Option<SharedString>| {
            if let Some(mode) = value.as_deref().and_then(PermissionMode::from_name) {
                store.request_session_permission_mode(session.id, mode);
            }
        },
        |_| {},
        move || {
            Some(SharedString::from(format!(
                "{}: {}",
                tr("Permissions", "权限"),
                permission_mode_label(session.meta.with(|meta| meta.permission_mode))
            )))
        },
        move || tr("No permission modes available.", "暂无可选权限模式。").to_owned(),
        move |entry: &SelectEntry| match PermissionMode::from_name(&entry.value) {
            Some(mode) => permission_option(session, mode),
            None => OptionRow::new(
                format!("permission-option-{}", entry.value),
                entry.title.to_string(),
            )
            .into_element(),
        },
        select_trigger(
            "permission-select",
            SelectSize::Compact,
            SelectTriggerTone::Quiet,
            false,
            move || open.get(),
            move || {
                format!(
                    "{}: {}",
                    tr("Permissions", "权限"),
                    permission_mode_label(session.meta.with(|meta| meta.permission_mode))
                )
            },
            None,
            move || match session.meta.with(|meta| meta.permission_mode) {
                PermissionMode::FullAccess => theme().destructive,
                PermissionMode::Ask | PermissionMode::AcceptEdits | PermissionMode::Auto => {
                    theme().foreground
                }
            },
        ),
    )
}

fn permission_option(session: SessionModel, mode: PermissionMode) -> AnyElement {
    OptionRow::new(
        format!("permission-option-{}", mode.as_str()),
        permission_mode_label(mode),
    )
    .description(permission_mode_description(mode))
    .title_color(move || match mode {
        PermissionMode::FullAccess => theme().destructive,
        PermissionMode::Ask | PermissionMode::AcceptEdits | PermissionMode::Auto => {
            theme().foreground
        }
    })
    .selected(move || session.meta.with(|meta| meta.permission_mode == mode))
    .into_element()
}

fn selected_effort_label(state: &EffortState) -> String {
    match &state.selected {
        Some(id) => state
            .options
            .iter()
            .find(|option| option.id == *id)
            .map(|option| effort_label(&option.id, Some(&option.label)))
            .unwrap_or_else(|| effort_label(id, None)),
        None => tr("Default", "默认"),
    }
}

#[derive(Clone, PartialEq)]
struct EffortChoice {
    value: Option<String>,
    label: String,
}

fn effort_option(
    store: Store,
    session: SessionModel,
    choice: ReadSignal<EffortChoice>,
    open: Signal<bool>,
) -> AnyElement {
    let initial = choice.get_untracked();
    let test_id = match &initial.value {
        Some(id) => format!("effort-option-{id}"),
        None => "effort-option-default".to_owned(),
    };
    OptionRow::new(test_id, initial.label)
        .selected(move || session.effort.with(|state| state.selected == choice.get().value))
        .on_press(move || {
            store.set_session_effort(session.id, choice.get_untracked().value);
            open.set(false);
        })
        .into_element()
}

fn model_option(
    store: Store,
    session: SessionModel,
    model: ReadSignal<ModelInfo>,
    open: Signal<bool>,
) -> AnyElement {
    let initial = model.get_untracked();
    let key = initial.key();
    let mut row = OptionRow::new(format!("model-option-{key}"), initial.name.clone())
        .selected(move || option_is_current(session, &model.get()))
        .on_press(move || {
            store.set_session_model(session.id, model.get_untracked());
            open.set(false);
        });
    if let Some(multiplier) = initial.credit_multiplier.clone() {
        row = row.badge_with_test_id(format!("model-multiplier-{key}"), multiplier);
    }
    row.into_element()
}

fn option_is_current(session: SessionModel, option: &ModelInfo) -> bool {
    session
        .meta
        .with(|meta| meta.model.as_ref().is_some_and(|current| same_model(current, option)))
}

/// Whether `current` (the session's current/observed model) refers to `option`.
fn same_model(current: &ModelInfo, option: &ModelInfo) -> bool {
    current.same_model(option)
}

fn model_display_name(model: &ModelInfo) -> String {
    match &model.credit_multiplier {
        Some(multiplier) => format!("{} · {multiplier}", model.name),
        None => model.name.clone(),
    }
}

fn current_model_label(session: SessionModel) -> String {
    let meta = session.meta.get();
    let models = session.models.get();
    match &meta.model {
        Some(current) => models
            .iter()
            .find(|option| same_model(current, option))
            .map(model_display_name)
            .unwrap_or_else(|| model_display_name(current)),
        None => tr("Default", "默认"),
    }
}
