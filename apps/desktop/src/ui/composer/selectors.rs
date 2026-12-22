//! Composer selectors: combined agent/model/thinking picker and permission mode.

use super::*;
use crate::agent::events::PermissionMode;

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
        .trigger(session_config_trigger(session))
        .child(session_config_panel(store, session, open))
}

fn session_config_trigger(session: SessionModel) -> impl IntoElement {
    view()
        .test_id("session-config-picker")
        .min_w(px(0.0))
        .max_w(px(280.0))
        .flex_row()
        .items_center()
        .gap(px(6.0))
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(10.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.30))
        .bg(move || theme().foreground.opacity(0.05))
        .hover(|s| s.bg(move || theme().foreground.opacity(0.10)))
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
            text(move || format!("{} ▾", session_config_label(session)))
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(12.0))
                .text_color(move || theme().foreground)
                .truncate(),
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
                                                                        &option.label,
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
    }
}

fn agent_option(
    store: Store,
    session: SessionModel,
    kind: ReadSignal<ProviderKind>,
    open: Signal<bool>,
) -> AnyElement {
    let initial = kind.get_untracked();
    view()
        .test_id(agent_test_id(initial))
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(move || {
            if session.meta.with(|meta| meta.provider == kind.get()) {
                theme().accent
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.bg(move || theme().foreground.opacity(0.06)))
        .cursor_pointer()
        .on_press(move || {
            store.set_session_provider(session.id, kind.get_untracked());
            open.set(false);
        })
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.0))
                .child(dynamic(move || {
                    let kind = kind.get();
                    svg(ImageSrc::svg_markup(provider_icon(kind)))
                        .flex_none()
                        .w(px(15.0))
                        .h(px(15.0))
                        .into_element()
                }))
                .child(
                    text(move || kind.get().display_name())
                        .text_size(px(13.0))
                        .text_color(move || theme().foreground),
                ),
        )
        .child(
            text(move || {
                if session.meta.with(|meta| meta.provider == kind.get()) {
                    "✓"
                } else {
                    ""
                }
            })
            .text_size(px(12.0))
            .text_color(move || theme().primary),
        )
        .into_element()
}

fn permission_mode_label(mode: PermissionMode) -> String {
    match mode {
        PermissionMode::Ask => tr("Default permissions", "默认权限"),
        PermissionMode::AcceptEdits => tr("Auto accept edits", "允许编辑"),
        PermissionMode::Auto => tr("Auto-review", "自动审批"),
        PermissionMode::FullAccess => tr("Full access", "完全访问"),
    }
}

fn permission_mode_description(mode: PermissionMode) -> String {
    match mode {
        PermissionMode::Ask => tr(
            "You approve actions when needed",
            "操作按需由你审批",
        ),
        PermissionMode::AcceptEdits => tr(
            "File edits are allowed directly; you approve other actions when needed",
            "文件编辑直接允许，其他操作按需由你审批",
        ),
        PermissionMode::Auto => tr(
            "The agent approves actions automatically; you confirm when needed",
            "由智能体自动审批操作，必要时由你确认",
        ),
        PermissionMode::FullAccess => tr(
            "Routine actions are allowed directly, including files outside the workspace and network commands",
            "常规操作直接允许，可访问工作区外文件和联网执行命令",
        ),
    }
}

pub(super) fn permission_select(store: Store, session: SessionModel, open: Signal<bool>) -> impl IntoElement {
    select()
        .items(move || {
            session
                .permission_modes
                .with(|modes| {
                    modes
                        .iter()
                        .copied()
                        .map(|mode| SelectItem::new(mode.as_str(), permission_mode_label(mode)))
                        .collect::<Vec<_>>()
                })
        })
        .value(move || {
            Some(SharedString::from(
                session.meta.with(|meta| meta.permission_mode.as_str()),
            ))
        })
        .open(move || Some(open.get()))
        .on_open_change(move |event: &SelectEvent| {
            if let SelectEvent::OpenChange(next, _) = event {
                open.set(*next);
            }
        })
        .on_change(move |value: &Option<SharedString>| {
            if let Some(mode) = value.as_deref().and_then(PermissionMode::from_name) {
                store.request_session_permission_mode(session.id, mode);
            }
        })
        .accessibility_label(move || {
            Some(SharedString::from(format!(
                "{}: {}",
                tr("Permissions", "权限"),
                permission_mode_label(session.meta.with(|meta| meta.permission_mode))
            )))
        })
        .item_class("rounded-[6px] focus:bg-accent")
        .popup_style(|s| {
            s.p(px(4.0))
                .rounded(px(12.0))
                .min_w(px(240.0))
                .border_1()
                .border_color(theme().border.opacity(0.45))
                .bg(theme().card.opacity(0.96))
        })
        .render_item(move |entry: &SelectEntry| {
            match PermissionMode::from_name(&entry.value) {
                Some(mode) => permission_option(session, mode),
                None => text(entry.title.clone()).into_element(),
            }
        })
        .trigger(
            view()
                .test_id("permission-select")
                .min_w(px(0.0))
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(10.0))
                .border_curve(BorderCurve::Continuous)
                .border_1()
                .border_color(move || theme().border.opacity(0.30))
                .bg(move || theme().foreground.opacity(0.05))
                .hover(|s| s.bg(move || theme().foreground.opacity(0.10)))
                .transition_colors()
                .active(|s| s.opacity(0.7))
                .cursor_pointer()
                .child(
                    text(move || {
                        format!(
                            "{}: {} ▾",
                            tr("Permissions", "权限"),
                            permission_mode_label(session.meta.with(|meta| meta.permission_mode))
                        )
                    })
                    .text_size(px(12.0))
                    .text_color(move || match session.meta.with(|meta| meta.permission_mode) {
                        PermissionMode::FullAccess => theme().destructive,
                        PermissionMode::Ask
                        | PermissionMode::AcceptEdits
                        | PermissionMode::Auto => theme().foreground,
                    })
                    .truncate(),
                ),
        )
}

fn permission_option(session: SessionModel, mode: PermissionMode) -> AnyElement {
    let test_id = format!("permission-option-{}", mode.as_str());
    view()
        .test_id(&test_id)
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.0))
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(move || {
            if session.meta.with(|meta| meta.permission_mode == mode) {
                theme().accent
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .cursor_pointer()
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex_col()
                .child(
                    text(permission_mode_label(mode))
                        .text_size(px(13.0))
                        .text_color(move || match mode {
                            PermissionMode::FullAccess => theme().destructive,
                            PermissionMode::Ask
                            | PermissionMode::AcceptEdits
                            | PermissionMode::Auto => theme().foreground,
                        }),
                )
                .child(
                    text(permission_mode_description(mode))
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground),
                ),
        )
        .child(
            text(move || {
                if session.meta.with(|meta| meta.permission_mode == mode) {
                    "✓"
                } else {
                    ""
                }
            })
            .text_size(px(12.0))
            .text_color(move || theme().primary),
        )
        .into_element()
}

fn effort_label(id: &str, fallback: &str) -> String {
    match id {
        "off" | "none" | "disabled" => tr("Off", "关闭"),
        "enabled" => tr("Default", "默认"),
        "minimal" => tr("Minimal", "极简"),
        "low" => tr("Low", "低"),
        "medium" => tr("Medium", "中"),
        "high" => tr("High", "高"),
        "xhigh" => tr("Extra high", "超高"),
        "max" => tr("Max", "最高"),
        _ if !fallback.is_empty() => fallback.to_owned(),
        _ => id.to_owned(),
    }
}

fn selected_effort_label(state: &EffortState) -> String {
    match &state.selected {
        Some(id) => state
            .options
            .iter()
            .find(|option| option.id == *id)
            .map(|option| effort_label(&option.id, &option.label))
            .unwrap_or_else(|| effort_label(id, id)),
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
    view()
        .test_id(&test_id)
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(move || {
            if session.effort.with(|state| state.selected == choice.get().value) {
                theme().accent
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.bg(move || theme().foreground.opacity(0.06)))
        .cursor_pointer()
        .on_press(move || {
            store.set_session_effort(session.id, choice.get_untracked().value);
            open.set(false);
        })
        .child(
            text(move || choice.get().label)
                .text_size(px(13.0))
                .text_color(move || theme().foreground),
        )
        .child(
            text(move || {
                if session.effort.with(|state| state.selected == choice.get().value) {
                    "✓"
                } else {
                    ""
                }
            })
            .text_size(px(12.0))
            .text_color(move || theme().primary),
        )
        .into_element()
}

fn model_option(
    store: Store,
    session: SessionModel,
    model: ReadSignal<ModelInfo>,
    open: Signal<bool>,
) -> AnyElement {
    let initial = model.get_untracked();
    let test_id = format!("model-option-{}", initial.key());
    let multiplier_id = format!("model-multiplier-{}", initial.key());
    let multiplier = initial.credit_multiplier.clone();
    let provider = initial.provider.clone().unwrap_or_default();
    let mut row = view()
        .test_id(&test_id)
        .w_full()
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .px(px(8.0))
        .py(px(6.0))
        .rounded(px(6.0))
        .bg(move || {
            if option_is_current(session, &model.get()) {
                theme().accent
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
        .hover(|s| s.bg(move || theme().foreground.opacity(0.06)))
        .cursor_pointer()
        .on_press(move || {
            store.set_session_model(session.id, model.get_untracked());
            open.set(false);
        })
        .child(
            text(move || model.get().name)
                .flex_1()
                .text_size(px(13.0))
                .text_color(move || theme().foreground)
                .truncate(),
        );
    if let Some(multiplier) = multiplier {
        row = row.child(
            view()
                .test_id(&multiplier_id)
                .flex_none()
                .px(px(5.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .bg(move || theme().foreground.opacity(0.06))
                .child(
                    text(move || multiplier.clone())
                        .text_size(px(10.5))
                        .text_color(move || theme().muted_foreground),
                ),
        );
    }
    row.child(
        text(provider)
            .text_size(px(11.0))
            .text_color(move || theme().muted_foreground),
    )
    .child(
        text(move || {
            if option_is_current(session, &model.get()) {
                "✓"
            } else {
                ""
            }
        })
        .text_size(px(12.0))
        .text_color(move || theme().primary),
    )
    .into_element()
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
