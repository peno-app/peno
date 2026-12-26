//! Composer selectors: combined agent/model/thinking picker and permission mode.

use super::*;
use crate::agent::events::{EffortOption, PermissionMode};
use crate::agent::provider::{self, ProviderKind};
use crate::ui::controls::{
    CHEVRON_DOWN_ICON, OptionRow, QUIET_TRIGGER_FONT_SIZE, QUIET_TRIGGER_HEIGHT,
    QUIET_TRIGGER_PADDING_X, QUIET_TRIGGER_RADIUS, SelectTriggerTone, agent_icon_tile, app_select,
    control_icon, quiet_trigger, select_trigger,
};
use crate::ui::labels::{permission_mode_description, permission_mode_label};
use nsh_base::{HoverCardEvent, hover_card};
use peno_daemon::state::effort_map_key;

const CHEVRON_RIGHT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#;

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
    let hovered_model = signal(None::<String>);
    popover()
        .open(move || Some(open.get()))
        .on_open_change(move |event: &PopoverEvent| {
            if let PopoverEvent::OpenChange(next, _) = event {
                open.set(*next);
                if *next {
                    store.ensure_models_loaded(session.id);
                } else {
                    hovered_model.set(None);
                }
            }
        })
        .placement(Placement::Top)
        .align(Align::End)
        .offset(Points(8.0))
        .margin(Points(8.0))
        .test_id("session-config-popover")
        .trigger(session_config_trigger(session, open))
        .child(session_config_panel(store, session, open, hovered_model))
}

fn session_config_trigger(session: SessionModel, open: Signal<bool>) -> impl IntoElement {
    let trigger = view()
        .test_id("session-config-picker")
        .h(px(QUIET_TRIGGER_HEIGHT))
        .min_w(px(0.0))
        .max_w(px(280.0))
        .flex_row()
        .items_center()
        .gap(px(8.0))
        .px(px(QUIET_TRIGGER_PADDING_X))
        .rounded(px(QUIET_TRIGGER_RADIUS))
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
            crate::ui::controls::agent_icon_tile(kind, 20.0).into_element()
        }))
        .child(
            text(move || session_config_label(session))
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(QUIET_TRIGGER_FONT_SIZE))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || theme().foreground)
                .truncate(),
        )
        .child(
            view()
                .flex_none()
                .text_color(move || theme().muted_foreground)
                .child(control_icon(CHEVRON_DOWN_ICON, 14.0)),
        );
    quiet_trigger!(trigger, move || open.get())
}

fn session_config_panel(
    store: Store,
    session: SessionModel,
    open: Signal<bool>,
    hovered_model: Signal<Option<String>>,
) -> impl IntoElement {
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
                                                    model_option(
                                                        store,
                                                        session,
                                                        model,
                                                        open,
                                                        hovered_model,
                                                    )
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
                    ),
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
        ProviderKind::Dsh => "agent-option-dsh",
        ProviderKind::Fx => "agent-option-fx",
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
            session.permission_modes.with(|modes| {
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

#[derive(Clone, PartialEq)]
enum EffortMenuState {
    Ready {
        options: Vec<EffortOption>,
        allow_default: bool,
    },
    Loading,
    Unavailable,
}

fn model_effort_menu_state(
    store: Store,
    session: SessionModel,
    kind: ProviderKind,
    model: &ModelInfo,
) -> EffortMenuState {
    let key = model.key();
    if option_is_current(session, model) {
        let state = session.effort.get();
        if !state.options.is_empty() {
            return EffortMenuState::Ready {
                options: state.options,
                allow_default: state.allow_default,
            };
        }
        if provider::provider(kind).effort_tracks_model_config() {
            let catalog = store.agent_model_catalog(kind);
            return match catalog.model_efforts.get(&key) {
                Some(Some(options)) if options.is_empty() => EffortMenuState::Unavailable,
                _ => EffortMenuState::Loading,
            };
        }
        return EffortMenuState::Unavailable;
    }
    if kind == ProviderKind::Codex {
        if model.reasoning_efforts.is_empty() {
            return EffortMenuState::Unavailable;
        }
        return EffortMenuState::Ready {
            options: model.reasoning_efforts.clone(),
            allow_default: true,
        };
    }
    let catalog = store.agent_model_catalog(kind);
    if provider::provider(kind).effort_tracks_model_config() {
        if let Some(entry) = catalog.model_efforts.get(&key) {
            return match entry {
                Some(options) if options.is_empty() => EffortMenuState::Unavailable,
                Some(options) => EffortMenuState::Ready {
                    options: options.clone(),
                    allow_default: catalog.effort_allow_default,
                },
                None => EffortMenuState::Loading,
            };
        }
        if model.is_default && !catalog.efforts.is_empty() {
            return EffortMenuState::Ready {
                options: catalog.efforts.clone(),
                allow_default: catalog.effort_allow_default,
            };
        }
        return EffortMenuState::Loading;
    }
    let options = store.agent_model_effort_options(kind, Some(model));
    if options.is_empty() {
        return EffortMenuState::Unavailable;
    }
    let allow_default = if matches!(kind, ProviderKind::Claude | ProviderKind::Pi) {
        provider::provider(kind)
            .default_effort_state()
            .allow_default
    } else {
        catalog.effort_allow_default
    };
    EffortMenuState::Ready {
        options,
        allow_default,
    }
}

fn effort_choices(options: Vec<EffortOption>, allow_default: bool) -> Vec<EffortChoice> {
    let mut choices = Vec::new();
    if allow_default {
        choices.push(EffortChoice {
            value: None,
            label: tr("Default", "默认").to_owned(),
        });
    }
    choices.extend(options.into_iter().map(|option| EffortChoice {
        label: effort_label(&option.id, Some(&option.label)),
        value: Some(option.id),
    }));
    choices
}

/// Effort a model inherits before it has its own recorded choice, mirroring
/// the daemon's fallback: agent default, then provider catalog default, then
/// the session's active level for shared-option providers.
fn fallback_model_effort(
    store: Store,
    session: SessionModel,
    kind: ProviderKind,
) -> Option<String> {
    store.agent_default_effort(kind).or_else(|| {
        if provider::provider(kind).effort_tracks_model_config() {
            store.agent_model_catalog(kind).effort_selected
        } else if kind == ProviderKind::Codex {
            None
        } else {
            session.effort.with(|state| state.selected.clone())
        }
    })
}

fn model_effort_summary(
    store: Store,
    session: SessionModel,
    kind: ProviderKind,
    model: &ModelInfo,
) -> Option<String> {
    if option_is_current(session, model) {
        let state = session.effort.get();
        if state.options.is_empty() {
            return None;
        }
        return match &state.selected {
            Some(id) => Some(effort_label(
                id,
                state
                    .options
                    .iter()
                    .find(|option| option.id == *id)
                    .map(|option| option.label.as_str()),
            )),
            None if state.allow_default => Some(tr("Default", "默认").to_owned()),
            None => None,
        };
    }
    let key = effort_map_key(kind, model);
    let recorded = session
        .effort_by_model
        .with(|efforts| efforts.get(&key).cloned())?;
    match recorded {
        Some(id) => match model_effort_menu_state(store, session, kind, model) {
            EffortMenuState::Ready {
                options,
                allow_default,
            } => options
                .iter()
                .find(|option| option.id == id)
                .map(|option| effort_label(&id, Some(&option.label)))
                .or_else(|| allow_default.then(|| tr("Default", "默认").to_owned())),
            _ => Some(effort_label(&id, None)),
        },
        None => {
            let allow_default = matches!(
                model_effort_menu_state(store, session, kind, model),
                EffortMenuState::Ready {
                    allow_default: true,
                    ..
                }
            );
            allow_default.then(|| tr("Default", "默认").to_owned())
        }
    }
}

fn model_effort_trailing(
    store: Store,
    session: SessionModel,
    kind: ProviderKind,
    model: ReadSignal<ModelInfo>,
    key: &str,
    hovered_model: Signal<Option<String>>,
) -> Option<AnyElement> {
    if matches!(
        model_effort_menu_state(store, session, kind, &model.get()),
        EffortMenuState::Unavailable
    ) {
        return None;
    }
    let key = key.to_owned();
    let press_key = key.clone();
    Some(
        view()
            .test_id(&format!("model-effort-trigger-{key}"))
            .flex_none()
            .flex_row()
            .items_center()
            .gap(px(2.0))
            .px(px(4.0))
            .py(px(2.0))
            .rounded(px(4.0))
            .accessible(true)
            .role(AccessibilityRole::Button)
            .label(
                move || match model_effort_summary(store, session, kind, &model.get()) {
                    Some(summary) => format!("{}: {summary}", tr("Thinking", "思考程度")),
                    None => tr("Thinking", "思考程度").to_owned(),
                },
            )
            .hover(|s| s.bg(move || theme().foreground.opacity(0.06)))
            .focus(|s| s.bg(move || theme().foreground.opacity(0.06)))
            .transition_colors()
            .on_press(move || {
                let current = model.get_untracked();
                let state = model_effort_menu_state(store, session, kind, &current);
                if matches!(state, EffortMenuState::Unavailable) {
                    return;
                }
                hovered_model.set(Some(press_key.clone()));
                if matches!(state, EffortMenuState::Loading) {
                    store.ensure_agent_model_efforts_loaded(kind, &current);
                }
            })
            .child(when(
                move || model_effort_summary(store, session, kind, &model.get()).is_some(),
                move || {
                    text(move || {
                        model_effort_summary(store, session, kind, &model.get()).unwrap_or_default()
                    })
                    .text_size(px(11.0))
                    .text_color(move || theme().muted_foreground)
                },
            ))
            .child(
                view()
                    .flex_none()
                    .text_color(move || theme().muted_foreground)
                    .child(control_icon(CHEVRON_RIGHT_ICON, 12.0)),
            )
            .into_element(),
    )
}

fn model_effort_option(
    store: Store,
    session: SessionModel,
    kind: ProviderKind,
    model: ReadSignal<ModelInfo>,
    choice: ReadSignal<EffortChoice>,
    open: Signal<bool>,
    hovered_model: Signal<Option<String>>,
) -> AnyElement {
    let initial = choice.get_untracked();
    let test_id = match &initial.value {
        Some(id) => format!("effort-option-{id}"),
        None => "effort-option-default".to_owned(),
    };
    OptionRow::new(test_id, initial.label)
        .selected(move || {
            let current = model.get();
            let selected = if option_is_current(session, &current) {
                session.effort.with(|state| state.selected.clone())
            } else {
                let key = effort_map_key(kind, &current);
                match session
                    .effort_by_model
                    .with(|efforts| efforts.get(&key).cloned())
                {
                    Some(recorded) => recorded,
                    None => {
                        let fallback = fallback_model_effort(store, session, kind);
                        match model_effort_menu_state(store, session, kind, &current) {
                            EffortMenuState::Ready { options, .. } => {
                                fallback.filter(|id| options.iter().any(|option| option.id == *id))
                            }
                            _ => None,
                        }
                    }
                }
            };
            selected == choice.get().value
        })
        .on_press(move || {
            store.set_session_model_effort(
                session.id,
                model.get_untracked(),
                choice.get_untracked().value,
            );
            hovered_model.set(None);
            open.set(false);
        })
        .into_element()
}

fn model_effort_menu(
    store: Store,
    session: SessionModel,
    kind: ProviderKind,
    model: ReadSignal<ModelInfo>,
    key: &str,
    open: Signal<bool>,
    hovered_model: Signal<Option<String>>,
) -> impl IntoElement {
    view()
        .test_id(&format!("model-effort-menu-{key}"))
        .w(px(196.0))
        .p(px(8.0))
        .rounded(px(14.0))
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border.opacity(0.45))
        .bg(move || theme().card)
        .shadow_md()
        .flex_col()
        .child(
            view()
                .w_full()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .px(px(8.0))
                .pt(px(6.0))
                .pb(px(4.0))
                .child(
                    text(move || tr("Thinking", "思考程度"))
                        .flex_none()
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().muted_foreground),
                )
                .child(
                    text(move || model.get().name)
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(11.0))
                        .text_color(move || theme().muted_foreground)
                        .truncate(),
                ),
        )
        .child(dynamic(move || {
            let current = model.get();
            match model_effort_menu_state(store, session, kind, &current) {
                EffortMenuState::Loading => view()
                    .w_full()
                    .px(px(8.0))
                    .py(px(8.0))
                    .child(
                        text(move || tr("Loading thinking levels…", "正在加载思考程度…"))
                            .text_size(px(12.0))
                            .text_color(move || theme().muted_foreground),
                    )
                    .into_element(),
                EffortMenuState::Unavailable => view()
                    .w_full()
                    .px(px(8.0))
                    .py(px(8.0))
                    .child(
                        text(move || {
                            tr(
                                "No thinking levels for this model",
                                "当前模型没有思考程度选项",
                            )
                        })
                        .text_size(px(12.0))
                        .text_color(move || theme().muted_foreground),
                    )
                    .into_element(),
                EffortMenuState::Ready {
                    options,
                    allow_default,
                } => view()
                    .w_full()
                    .flex_col()
                    .child(each(
                        move || effort_choices(options.clone(), allow_default),
                        |choice: &EffortChoice| choice.value.clone(),
                        move |choice, _| {
                            model_effort_option(
                                store,
                                session,
                                kind,
                                model,
                                choice,
                                open,
                                hovered_model,
                            )
                        },
                    ))
                    .into_element(),
            }
        }))
}

fn model_option(
    store: Store,
    session: SessionModel,
    model: ReadSignal<ModelInfo>,
    open: Signal<bool>,
    hovered_model: Signal<Option<String>>,
) -> AnyElement {
    let initial = model.get_untracked();
    let key = initial.key();
    let kind = session.meta.with_untracked(|meta| meta.provider);
    let trailing_key = key.clone();
    let row = OptionRow::new(format!("model-option-{key}"), initial.name.clone())
        .selected(move || option_is_current(session, &model.get()))
        .trailing(move || {
            model_effort_trailing(store, session, kind, model, &trailing_key, hovered_model)
        })
        .on_press(move || {
            store.set_session_model(session.id, model.get_untracked());
            hovered_model.set(None);
            open.set(false);
        });
    let row = if let Some(multiplier) = initial.credit_multiplier.clone() {
        row.badge_with_test_id(format!("model-multiplier-{key}"), multiplier)
    } else {
        row
    };
    let row_element = row.into_element();
    let open_key = key.clone();
    let close_key = key.clone();
    hover_card()
        .open(move || {
            Some(hovered_model.with(|hovered| hovered.as_deref() == Some(open_key.as_str())))
        })
        .open_delay(move || {
            if hovered_model.with(|hovered| hovered.is_some()) {
                0.03
            } else {
                0.14
            }
        })
        .close_delay(280.0)
        .placement(Placement::Right)
        .align(Align::Start)
        .offset(Points(6.0))
        .margin(Points(8.0))
        .on_open_change(move |event: &HoverCardEvent| {
            if let HoverCardEvent::OpenChange(next, _) = event {
                if *next {
                    let current = model.get_untracked();
                    let state = model_effort_menu_state(store, session, kind, &current);
                    if !matches!(state, EffortMenuState::Unavailable) {
                        hovered_model.set(Some(close_key.clone()));
                        if matches!(state, EffortMenuState::Loading) {
                            store.ensure_agent_model_efforts_loaded(kind, &current);
                        }
                    }
                } else if hovered_model
                    .with_untracked(|hovered| hovered.as_deref() == Some(close_key.as_str()))
                {
                    hovered_model.set(None);
                }
            }
        })
        .trigger(view().w_full().child(row_element))
        .child(model_effort_menu(
            store,
            session,
            kind,
            model,
            &key,
            open,
            hovered_model,
        ))
        .into_element()
}

fn option_is_current(session: SessionModel, option: &ModelInfo) -> bool {
    session.meta.with(|meta| {
        meta.model
            .as_ref()
            .is_some_and(|current| same_model(current, option))
    })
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
        None => tr("Default", "默认").to_owned(),
    }
}
