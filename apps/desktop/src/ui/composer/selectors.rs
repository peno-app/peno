//! Composer selectors: combined agent/model/thinking picker and permission mode.

use super::*;
use crate::agent::events::{EffortOption, PermissionMode};
use crate::agent::provider::{self, ProviderKind};
use crate::ui::controls::{
    CHEVRON_DOWN_ICON, OptionRow, QUIET_TRIGGER_FONT_SIZE, QUIET_TRIGGER_HEIGHT,
    QUIET_TRIGGER_PADDING_X, QUIET_TRIGGER_RADIUS, SelectTriggerTone, app_select, control_icon,
    provider_icon_view, quiet_trigger, select_trigger, spinning_refresh_icon,
};
use crate::ui::labels::{permission_mode_description, permission_mode_label};
use nsh_base::{HoverCardEvent, hover_card, toolbar};
use nsh_core::element::{LinkedSignal, linked_signal};
use nsh_core::geometry::Axis;
use peno_daemon::state::effort_map_key;

const CHEVRON_RIGHT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#;
const MANAGE_AGENTS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M3 4h7m4 0h7M3 12h5m4 0h9M3 20h9m4 0h5M14 2v4m-6 4v4m8 4v4"/></svg>"#;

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
        .min_w(px(0.0))
        .flex_shrink(1.0)
        .popup_class("transition-opacity duration-150 motion-reduce:duration-0")
        .popup_starting_class("opacity-0")
        .popup_ending_class("opacity-0")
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
        // Scope search, preview and flyouts to this opening, including /model.
        .child(dynamic(move || session_config_panel(store, session, open)))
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
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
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
            crate::ui::controls::provider_icon_view(kind, 18.0).into_element()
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

const AGENT_RAIL_WIDTH: f32 = 54.0;
const AGENT_RAIL_GAP: f32 = 8.0;
const MODEL_PANE_WIDTH: f32 = 322.0;
const MODEL_SCROLLBAR_GUTTER: f32 = 12.0;
const PICKER_PADDING: f32 = 8.0;

fn session_config_panel(
    store: Store,
    session: SessionModel,
    open: Signal<bool>,
) -> impl IntoElement {
    // A quick reopen can reuse the panel during its closing transition.
    let query = linked_signal(move || open.with(|_| String::new()));
    let preview = linked_signal(move || open.with(|_| None::<ProviderKind>));
    let filter = computed(move || query.with(|q| q.trim().to_lowercase()));
    let provider = computed(move || session.meta.with(|m| m.provider));
    let started = computed(move || session.meta.with(|m| m.started));
    let matches = computed(move || {
        let q = filter.get();
        let kind = provider.get();
        let mut kinds = store.agents_signal().with(|agents| {
            agents
                .iter()
                .filter(|agent| !started.get() && store.is_status_selectable(agent))
                .map(|agent| agent.kind)
                .collect::<Vec<_>>()
        });
        // The active catalog comes from this session; other groups reuse the
        // daemon's cached listings and never spawn probes just for a search.
        kinds.retain(|&k| k != kind);
        kinds.insert(0, kind);
        kinds
            .into_iter()
            .filter(|&k| {
                if agent_matches(k, &q) {
                    return true;
                }
                let has_match =
                    |models: &[ModelInfo]| models.iter().any(|model| model_matches(model, &q));
                if k == kind {
                    session.models.with(|models| has_match(models))
                } else {
                    store
                        .agent_models_signal()
                        .with(|catalogs| catalogs.get(&k).is_some_and(|c| has_match(&c.models)))
                }
            })
            .collect::<Vec<_>>()
    });
    let visible = computed(move || {
        matches.with(|kinds| {
            preview
                .get()
                .filter(|k| kinds.contains(k))
                .or_else(|| kinds.first().copied())
        })
    });
    // A flyout belongs to a specific set of results, not just a model id.
    let hovered_model = linked_signal(move || {
        let _ = (open.get(), visible.get());
        filter.with(|_| None::<String>)
    });
    let agents = element_ref();
    let results = element_ref();
    effect(move || {
        if open.get() {
            agents.scroll_to_offset(px(0.0), false);
            results.scroll_to_offset(px(0.0), false);
        }
    });
    view()
        .test_id("session-config-panel")
        .w(move || {
            px(if started.get() {
                MODEL_PANE_WIDTH
            } else {
                MODEL_PANE_WIDTH + AGENT_RAIL_WIDTH + AGENT_RAIL_GAP
            })
        })
        .p(px(PICKER_PADDING))
        .rounded_2xl()
        .border_curve(BorderCurve::Continuous)
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().popover)
        .shadow_md()
        .child(
            view()
                .m_1()
                .min_h(px(38.0))
                .px_3()
                .flex_row()
                .items_center()
                .gap_2()
                .rounded_lg()
                .border_1()
                .border_color(move || theme().input)
                .bg(move || theme().background)
                .focus_within(|s| s.border_color(move || theme().ring))
                .child(control_icon(SEARCH_ICON, 16.0))
                .child(
                    input()
                        .test_id("session-config-search")
                        .auto_focus(true)
                        .flex_1()
                        .min_w(px(0.0))
                        .h(px(32.0))
                        .text_sm()
                        .text_color(move || theme().foreground)
                        .placeholder_color(move || {
                            nsh_core::element::color(theme().muted_foreground)
                        })
                        .placeholder(move || tr("Find agent or model", "搜索智能体或模型"))
                        .label(move || tr("Find agent or model", "搜索智能体或模型"))
                        .value(move || query.get())
                        .auto_correct(false)
                        .auto_capitalize(AutoCapitalize::None)
                        .on_change(move |value: &str| {
                            query.set(value.to_owned());
                            agents.scroll_to_offset(px(0.0), false);
                            results.scroll_to_offset(px(0.0), false);
                        }),
                ),
        )
        .child(
            view()
                .w_full()
                .mt_1()
                .flex_row()
                .gap(px(AGENT_RAIL_GAP))
                .child(when(
                    move || !started.get(),
                    move || {
                        agent_rail(agents, matches, visible, move |kind| {
                            hovered_model.set(None);
                            preview.set(Some(kind));
                            results.scroll_to_offset(px(0.0), false);
                            if kind != provider.get_untracked() {
                                store.ensure_agent_models_loaded(kind);
                            }
                        })
                    },
                ))
                .child(view().flex_1().min_w(px(0.0)).child(dynamic(move || {
                    let Some(kind) = visible.get() else {
                        return text(move || {
                            tr("No matching agents or models", "没有匹配的智能体或模型")
                        })
                        .p_3()
                        .text_sm()
                        .text_color(move || theme().muted_foreground)
                        .into_element();
                    };
                    model_pane(store, session, kind, filter, open, hovered_model, results)
                        .into_element()
                }))),
        )
        .child(picker_divider())
        .child({
            let loading = computed(move || store.agent_model_catalog(provider.get()).loading);
            let refresh_label = move || {
                if loading.get() {
                    tr("Refreshing models…", "正在刷新模型…").to_owned()
                } else {
                    tr("Refresh models", "刷新模型").to_owned()
                }
            };
            view()
                .w_full()
                .px_2()
                .flex_row()
                .items_center()
                .gap_2()
                .child(
                    text(move || {
                        let catalog = store.agent_model_catalog(provider.get());
                        if catalog.loading {
                            tr("Refreshing models…", "正在刷新模型…").to_owned()
                        } else if catalog.last_error.is_some() {
                            tr("Refresh failed", "刷新失败").to_owned()
                        } else if catalog.loaded {
                            format!("{} {}", catalog.models.len(), tr("models", "个模型"))
                        } else {
                            String::new()
                        }
                    })
                    .test_id("session-config-models-status")
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(move || {
                        if store
                            .agent_model_catalog(provider.get())
                            .last_error
                            .is_some()
                        {
                            theme().destructive
                        } else {
                            theme().muted_foreground
                        }
                    }),
                )
                .child(
                    view()
                        .flex_none()
                        .tooltip(
                            tooltip()
                                .placement(Placement::Top)
                                .offset(Points(6.0))
                                .child(tooltip_bubble(refresh_label)),
                        )
                        .child(
                            IconButton::new(
                                "session-config-refresh-models",
                                refresh_label,
                                spinning_refresh_icon(move || loading.get(), 15.0),
                            )
                            .size(ControlSize::Md)
                            .tone(IconButtonTone::Default)
                            .disabled(move || loading.get())
                            .on_press(move || store.refresh_agent_models(provider.get_untracked()))
                            .into_element(),
                        ),
                )
                .child({
                    let manage_label = move || tr("Manage agents…", "管理智能体…").to_owned();
                    view()
                        .flex_none()
                        .tooltip(
                            tooltip()
                                .placement(Placement::Top)
                                .offset(Points(6.0))
                                .child(tooltip_bubble(manage_label)),
                        )
                        .child(
                            IconButton::new(
                                "session-config-manage-agents",
                                manage_label,
                                control_icon(MANAGE_AGENTS_ICON, 15.0),
                            )
                            .size(ControlSize::Md)
                            .tone(IconButtonTone::Default)
                            .on_press(move || {
                                open.set(false);
                                store.open_settings_at(crate::state::SettingsTab::Agents);
                            })
                            .into_element(),
                        )
                })
        })
}

fn agent_matches(kind: ProviderKind, query: &str) -> bool {
    kind.display_name().to_lowercase().contains(query) || kind.as_str().contains(query)
}

fn model_matches(model: &ModelInfo, query: &str) -> bool {
    model.name.to_lowercase().contains(query) || model.key().to_lowercase().contains(query)
}

// Never send a model from another provider to an already-started session.
// The store applies the daemon's authoritative snapshot before returning.
fn activate_provider(store: Store, session: SessionModel, kind: ProviderKind) -> bool {
    if session.meta.with_untracked(|meta| meta.provider == kind) {
        return true;
    }
    if session.meta.with_untracked(|meta| meta.started) || !store.is_agent_available(kind) {
        return false;
    }
    store.set_session_provider(session.id, kind);
    session.meta.with_untracked(|meta| meta.provider == kind)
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

fn draft_pane_height() -> Points {
    // Seven icon buttons at full height; leave room above the centered composer.
    px((window().height.0 * 0.36).clamp(156.0, 270.0))
}

fn agent_rail(
    agents: ElementRef,
    matches: Memo<Vec<ProviderKind>>,
    visible: Memo<Option<ProviderKind>>,
    browse: impl Fn(ProviderKind) + Copy + 'static,
) -> impl IntoElement {
    scroll()
        .test_id("agent-section")
        .element_ref(&agents)
        .flex_none()
        .w(px(AGENT_RAIL_WIDTH))
        .h(draft_pane_height)
        .border_r_1()
        .border_color(move || theme().border)
        .child(
            toolbar()
                .axis(Axis::Vertical)
                .accessibility_label(move || Some(tr("Agents", "智能体").into()))
                .py_1()
                .pl_2()
                .gap_1()
                .child(each(
                    matches,
                    |kind: &ProviderKind| *kind,
                    move |kind, _| {
                        let kind = kind.get_untracked();
                        let name = move || kind.display_name().to_owned();
                        view()
                            .self_start()
                            .tooltip(
                                tooltip()
                                    .placement(Placement::Left)
                                    .child(tooltip_bubble(name)),
                            )
                            .child(
                                IconButton::new(
                                    agent_test_id(kind),
                                    name,
                                    provider_icon_view(kind, 20.0),
                                )
                                .size(ControlSize::Lg)
                                .tone(IconButtonTone::Sidebar)
                                .selected(move || visible.get() == Some(kind))
                                .on_press(move || browse(kind))
                                .into_element(),
                            )
                    },
                )),
        )
}

fn model_pane(
    store: Store,
    session: SessionModel,
    kind: ProviderKind,
    filter: Memo<String>,
    open: Signal<bool>,
    hovered_model: LinkedSignal<Option<String>>,
    results: ElementRef,
) -> impl IntoElement {
    let active = computed(move || session.meta.with(|meta| meta.provider == kind));
    let started = session.meta.with(|meta| meta.started);
    let models = computed(move || {
        let q = filter.get();
        let all = agent_matches(kind, &q);
        let filtered = |models: &[ModelInfo]| {
            models
                .iter()
                .filter(|model| all || model_matches(model, &q))
                .cloned()
                .collect::<Vec<_>>()
        };
        if active.get() {
            session.models.with(|models| filtered(models))
        } else {
            store.agent_models_signal().with(|catalogs| {
                catalogs
                    .get(&kind)
                    .map(|c| filtered(&c.models))
                    .unwrap_or_default()
            })
        }
    });
    let loading = computed(move || {
        store
            .agent_models_signal()
            .with(|catalogs| catalogs.get(&kind).is_some_and(|c| c.loading))
            || (active.get() && !session.models_loaded.get())
    });
    view()
        .w_full()
        .when(!started, |pane| pane.h(draft_pane_height))
        .child(
            view()
                .min_h(px(38.0))
                .px_2()
                .flex_row()
                .items_center()
                .gap_2()
                .when(started, |header| {
                    header.child(provider_icon_view(kind, 19.0))
                })
                .child(
                    text(kind.display_name())
                        .test_id("session-config-agent-title")
                        .role(AccessibilityRole::Header)
                        .flex_1()
                        .min_w(px(0.0))
                        .truncate()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                // An agent may not publish models. Keep its configured default usable
                // even while its listing loads, but never offer it for a model-only hit.
                .child(when(
                    move || !active.get() && filter.with(|q| agent_matches(kind, q)),
                    move || {
                        Button::new(crate::i18n::use_default_model)
                            .test_id("session-config-use-default")
                            .size(ControlSize::Sm)
                            .tone(ButtonTone::Ghost)
                            .on_press(move || {
                                if activate_provider(store, session, kind) {
                                    open.set(false);
                                }
                            })
                            .into_element()
                    },
                )),
        )
        .child(
            scroll()
                .element_ref(&results)
                .test_id("model-section")
                .w_full()
                .when(!started, |s| s.flex_1().min_h(px(0.0)))
                .when(started, |s| {
                    s.max_h(move || px((window().height.0 * 0.46).clamp(156.0, 360.0) - 38.0))
                })
                .child(
                    // Keep row fills and hit targets clear of the overlay scrollbar.
                    view()
                        .w_full()
                        .pr(px(MODEL_SCROLLBAR_GUTTER))
                        .child(each(
                            models,
                            |model: &ModelInfo| model.key(),
                            move |model, _| {
                                model_option(store, session, kind, model, open, hovered_model)
                            },
                        ))
                        .child(when(
                            move || models.with(Vec::is_empty),
                            move || {
                                view()
                                    .p_2()
                                    .flex_row()
                                    .items_center()
                                    .gap_2()
                                    .child(when(loading, || {
                                        control_icon(crate::ui::theme::signal_icon(), 18.0)
                                    }))
                                    .child(
                                        text(move || {
                                            if loading.get() {
                                                tr("Loading models…", "正在加载模型…")
                                            } else {
                                                tr("No models available", "暂无可用模型")
                                            }
                                        })
                                        .text_sm()
                                        .text_color(move || theme().muted_foreground),
                                    )
                            },
                        ))
                        .child(when(
                            move || !models.with(Vec::is_empty) && loading.get(),
                            || {
                                text(move || tr("Refreshing…", "正在刷新…"))
                                    .test_id("model-refreshing")
                                    .p_2()
                                    .text_xs()
                                    .text_color(move || theme().muted_foreground)
                            },
                        )),
                ),
        )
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
            move || short_permission_label(session.meta.with(|meta| meta.permission_mode)),
            Some(
                view()
                    .text_color(move || theme().muted_foreground)
                    .child(control_icon(crate::ui::controls::SHIELD_ICON, 17.0))
                    .into_element(),
            ),
            move || match session.meta.with(|meta| meta.permission_mode) {
                PermissionMode::FullAccess => theme().destructive,
                PermissionMode::Ask | PermissionMode::AcceptEdits | PermissionMode::Auto => {
                    theme().foreground
                }
            },
        ),
    )
    // Select measures titles, not the longer permission descriptions.
    .popup_class("w-96")
}

fn short_permission_label(mode: PermissionMode) -> String {
    match mode {
        PermissionMode::Ask => tr("Ask", "询问"),
        PermissionMode::AcceptEdits => tr("Accept edits", "允许编辑"),
        PermissionMode::Auto => tr("Auto", "自动"),
        PermissionMode::FullAccess => permission_mode_label(mode),
    }
}

fn permission_option(session: SessionModel, mode: PermissionMode) -> AnyElement {
    OptionRow::new(
        format!("permission-option-{}", mode.as_str()),
        short_permission_label(mode),
    )
    .leading(control_icon(
        match mode {
            PermissionMode::Ask => crate::ui::controls::SHIELD_ICON,
            PermissionMode::AcceptEdits => crate::ui::PEN_ICON,
            PermissionMode::Auto => SKILL_ICON,
            PermissionMode::FullAccess => BOLT_ICON,
        },
        18.0,
    ))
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
    if option_is_current(session, kind, model) {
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
        if !model.reasoning_efforts.is_empty() {
            return EffortMenuState::Ready {
                options: model.reasoning_efforts.clone(),
                allow_default: false,
            };
        }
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
    peno_chat_presentation::fallback_model_effort(
        store.agent_default_effort(kind),
        store.agent_model_catalog(kind).effort_selected,
        provider::provider(kind).effort_tracks_model_config(),
        kind == ProviderKind::Codex,
        || session.effort.with(|state| state.selected.clone()),
    )
}

fn model_effort_summary(
    store: Store,
    session: SessionModel,
    kind: ProviderKind,
    model: &ModelInfo,
) -> Option<String> {
    if option_is_current(session, kind, model) {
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

// Both coordinates are local to the full model row, excluding the agent rail.
fn effort_flyout_side(x: Points, row_width: Points) -> Placement {
    if x < row_width * 0.5 {
        Placement::Left
    } else {
        Placement::Right
    }
}

// HoverCard anchors to the model row. Clear the picker border and keep the
// same 6 pt gap outside the rail on the left or the scrollbar on the right.
fn effort_flyout_offset(side: Placement, started: bool) -> Points {
    let inset = match side {
        Placement::Right => MODEL_SCROLLBAR_GUTTER,
        Placement::Left if !started => AGENT_RAIL_WIDTH + AGENT_RAIL_GAP,
        _ => 0.0,
    };
    px(inset + PICKER_PADDING + 1.0 + 6.0)
}

fn model_effort_trailing(
    store: Store,
    session: SessionModel,
    kind: ProviderKind,
    model: ReadSignal<ModelInfo>,
    key: &str,
    hovered_model: LinkedSignal<Option<String>>,
    side: Signal<Placement>,
) -> Option<AnyElement> {
    if matches!(
        model_effort_menu_state(store, session, kind, &model.get()),
        EffortMenuState::Unavailable
    ) {
        return None;
    }
    let press_key = key.to_owned();
    Some(
        button()
            .test_id(&format!("model-effort-trigger-{key}"))
            .flex_none()
            .flex_row()
            .items_center()
            .gap(px(2.0))
            .px(px(4.0))
            .py(px(2.0))
            .rounded(px(4.0))
            .accessibility_label(move || {
                Some(
                    match model_effort_summary(store, session, kind, &model.get()) {
                        Some(summary) => format!("{}: {summary}", tr("Thinking", "思考程度")),
                        None => tr("Thinking", "思考程度"),
                    }
                    .into(),
                )
            })
            .active(|s| s.opacity(0.7))
            .focus_visible(|s| s.outline(px(2.0)).outline_color(move || theme().ring))
            .hover(|s| s.bg(move || theme().foreground.opacity(0.06)))
            .focus(|s| s.bg(move || theme().foreground.opacity(0.06)))
            .transition_colors()
            .on_press(move || {
                let current = model.get_untracked();
                let state = model_effort_menu_state(store, session, kind, &current);
                if matches!(state, EffortMenuState::Unavailable) {
                    return;
                }
                // Keyboard and touch activation have no preceding mouse move.
                side.set(Placement::Right);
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
                    .text_size(px(13.0))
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
    hovered_model: LinkedSignal<Option<String>>,
) -> AnyElement {
    let initial = choice.get_untracked();
    let test_id = match &initial.value {
        Some(id) => format!("effort-option-{id}"),
        None => "effort-option-default".to_owned(),
    };
    OptionRow::new(test_id, initial.label)
        .selected(move || {
            let current = model.get();
            let selected = if option_is_current(session, kind, &current) {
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
            let chosen = model.get_untracked();
            let value = choice.get_untracked().value;
            if !activate_provider(store, session, kind) {
                return;
            }
            store.set_session_model_effort(session.id, chosen, value);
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
    hovered_model: LinkedSignal<Option<String>>,
) -> impl IntoElement {
    view()
        .test_id(&format!("model-effort-menu-{key}"))
        .w(px(214.0))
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
                    text(move || tr("Thinking level", "思考程度"))
                        .flex_none()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(move || theme().foreground),
                )
                .child(
                    text(move || model.get().name)
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(13.0))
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
    kind: ProviderKind,
    model: ReadSignal<ModelInfo>,
    open: Signal<bool>,
    hovered_model: LinkedSignal<Option<String>>,
) -> AnyElement {
    let initial = model.get_untracked();
    // Models from different agents can have the same provider-local id.
    let key = if session.meta.with_untracked(|m| m.provider == kind) {
        initial.key()
    } else {
        format!("{}:{}", kind.as_str(), initial.key())
    };
    let row_width = stored(Points::ZERO);
    let pointer_half = stored(None::<Placement>);
    let side = signal(Placement::Right);
    let track_pointer = move |event: &MouseEvent| {
        let half = effort_flyout_side(event.position.x, row_width.get());
        // Keep a native screen-edge flip until the pointer crosses the row midpoint.
        if pointer_half.replace(Some(half)) != Some(half) {
            side.set(half);
        }
    };
    let trailing_key = key.clone();
    let row = OptionRow::new(format!("model-option-{key}"), initial.name.clone())
        .selected(move || option_is_current(session, kind, &model.get()))
        .trailing(move || {
            model_effort_trailing(
                store,
                session,
                kind,
                model,
                &trailing_key,
                hovered_model,
                side,
            )
        })
        .on_press(move || {
            let chosen = model.get_untracked();
            if !activate_provider(store, session, kind) {
                return;
            }
            store.set_session_model(session.id, chosen);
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
                30.0
            } else {
                140.0
            }
        })
        .close_delay(280.0)
        .placement(side)
        .align(Align::Start)
        .offset(move || effort_flyout_offset(side.get(), session.meta.with(|meta| meta.started)))
        .margin(Points(8.0))
        .on_position(move |event: &HoverCardEvent| {
            // If NSH flips at a screen edge, adjust the gap for the actual side.
            if let HoverCardEvent::Position(placement, ..) = event {
                side.set(*placement);
            }
        })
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
                } else if hovered_model.get_untracked().as_deref() == Some(close_key.as_str()) {
                    hovered_model.set(None);
                }
            }
        })
        .trigger(
            view()
                .w_full()
                .on_layout(move |frame: &Bounds<Points>| {
                    row_width.replace(frame.size.width);
                })
                .on_mouse_enter(move |event: &MouseEvent| {
                    pointer_half.replace(None);
                    track_pointer(event);
                })
                .on_mouse_move(track_pointer)
                .child(row_element),
        )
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

fn option_is_current(session: SessionModel, kind: ProviderKind, option: &ModelInfo) -> bool {
    session.meta.with(|meta| {
        meta.provider == kind
            && meta
                .model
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effort_flyout_splits_at_the_model_row_midpoint() {
        for width in [292.0, 241.0] {
            let middle = px(width * 0.5);
            assert_eq!(
                effort_flyout_side(middle - px(1.0), px(width)),
                Placement::Left
            );
            assert_eq!(effort_flyout_side(middle, px(width)), Placement::Right);
            assert_eq!(
                effort_flyout_side(middle + px(1.0), px(width)),
                Placement::Right
            );
        }
    }
}
