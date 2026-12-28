//! Shared agent and model selection.
//!
//! Every agent/model picker in the app (Settings defaults, bot/automation
//! dialogs and the composer) uses this component and its source abstraction,
//! so option rows, loading states, search, provider icons and switching
//! behavior stay in one place.

use nsh_base::theme;
use nsh_base::{HoverCardEvent, PopoverEvent, button, hover_card, popover, toolbar, tooltip};
use nsh_core::element::{LinkedSignal, input, linked_signal};
use nsh_core::geometry::Axis;
use nsh_core::prelude::*;

use super::controls::{
    Button, ButtonTone, ControlSize, IconButton, IconButtonTone, OptionRow, control_icon,
    provider_icon_view, spinning_refresh_icon,
};
use super::labels::effort_label;
use crate::agent::events::{EffortOption, ModelInfo};
use crate::agent::provider::ProviderKind;
use crate::i18n::tr;
use crate::state::{SettingsTab, Store};

const MANAGE_AGENTS_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M3 4h7m4 0h7M3 12h5m4 0h9M3 20h9m4 0h5M14 2v4m-6 4v4m8 4v4"/></svg>"#;
const SEARCH_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="10.5" cy="10.5" r="7.5"/><path d="m16 16 5 5"/></svg>"#;
const CHEVRON_RIGHT_ICON: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#;

fn tooltip_bubble(label: impl Fn() -> String + 'static) -> impl IntoElement {
    view()
        .px(px(9.0))
        .py(px(6.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(
            text(label)
                .text_size(px(13.0))
                .text_color(move || theme().foreground),
        )
}

const AGENT_RAIL_WIDTH: f32 = 54.0;
const AGENT_RAIL_GAP: f32 = 8.0;
const MODEL_PANE_WIDTH: f32 = 322.0;
const MODEL_SCROLLBAR_GUTTER: f32 = 12.0;
const PICKER_PADDING: f32 = 8.0;

/// What one agent/model selection controls.
pub(crate) trait AgentModelSource: Clone + Copy + 'static {
    fn store(self) -> Store;
    /// Currently selected agent (reactive).
    fn agent(self) -> ProviderKind;
    /// Currently selected model; `None` means the provider default (reactive).
    fn model(self) -> Option<ModelInfo>;
    /// Whether the session has started (composer locks the agent after send).
    fn started(self) -> bool {
        false
    }
    fn models_for(self, kind: ProviderKind) -> Vec<ModelInfo>;
    fn models_loaded(self, kind: ProviderKind) -> bool;
    fn models_loading(self, kind: ProviderKind) -> bool;
    /// Commit an agent choice; returns whether the selection is valid.
    fn select_agent(self, kind: ProviderKind) -> bool;
    /// Commit a model choice (`None` restores the provider default).
    fn select_model(self, kind: ProviderKind, model: Option<ModelInfo>) -> bool;
    /// Keep the agent choice and clear an explicit model to its default.
    fn use_default_model(self, kind: ProviderKind) -> bool {
        self.select_agent(kind)
    }
    fn ensure_models(self, kind: ProviderKind);
    fn ensure_models_on_open(self) {
        self.ensure_models(self.agent());
    }
    /// Thinking-level choices for a model (or the default-model row when the
    /// model id is empty).
    fn effort_menu_state(self, _kind: ProviderKind, _model: &ModelInfo) -> EffortMenuState {
        EffortMenuState::Unavailable
    }
    fn effort_summary(self, _kind: ProviderKind, _model: &ModelInfo) -> Option<String> {
        None
    }
    fn effort_selected(
        self,
        _kind: ProviderKind,
        _model: &ModelInfo,
        _value: Option<&str>,
    ) -> bool {
        false
    }
    fn choose_effort(
        self,
        _kind: ProviderKind,
        _model: &ModelInfo,
        _value: Option<String>,
    ) -> bool {
        false
    }
    fn effort_available(self, kind: ProviderKind, model: &ModelInfo) -> bool {
        !matches!(
            self.effort_menu_state(kind, model),
            EffortMenuState::Unavailable
        )
    }
    fn prepare_effort(self, kind: ProviderKind, model: &ModelInfo) {
        if matches!(
            self.effort_menu_state(kind, model),
            EffortMenuState::Loading
        ) {
            self.store().ensure_agent_model_efforts_loaded(kind, model);
        }
    }
}

#[derive(Clone, PartialEq)]
pub(crate) struct EffortChoice {
    pub value: Option<String>,
    pub label: String,
}

#[derive(Clone, PartialEq)]
pub(crate) enum EffortMenuState {
    Ready {
        options: Vec<EffortOption>,
        allow_default: bool,
    },
    Loading,
    Unavailable,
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

#[derive(Clone, Copy)]
pub(crate) enum PickerRail {
    /// Composer: browsing changes the preview without committing the agent.
    Preview,
    /// Form fields: choosing an agent commits it and closes the picker.
    CommitClose,
    /// Settings defaults: choosing an agent updates the default and keeps
    /// the picker open to choose its model and thinking level.
    CommitKeepOpen,
}

#[derive(Clone)]
pub(crate) struct PickerFieldIds {
    pub agent_option_prefix: String,
    pub model_option_prefix: String,
    pub default_model_option: String,
    pub multiplier_prefix: Option<String>,
}

impl PickerFieldIds {
    pub(crate) fn new(
        agent_option_prefix: impl Into<String>,
        model_option_prefix: impl Into<String>,
        default_model_option: impl Into<String>,
        multiplier_prefix: Option<&str>,
    ) -> Self {
        Self {
            agent_option_prefix: agent_option_prefix.into(),
            model_option_prefix: model_option_prefix.into(),
            default_model_option: default_model_option.into(),
            multiplier_prefix: multiplier_prefix.map(str::to_owned),
        }
    }
}

/// Presentation flags for the shared picker: the composer shows search,
/// previewing agent rail, effort flyouts and footer actions; form fields open
/// the same panel with direct agent selection and a Default model row.
#[derive(Clone)]
pub(crate) struct PickerPresentation {
    pub agent_option_prefix: String,
    pub model_option_prefix: String,
    /// When set, a selectable Default model row is shown with this test id.
    pub default_model_option: Option<String>,
    pub multiplier_prefix: Option<String>,
    /// How choosing a rail agent behaves.
    pub rail: PickerRail,
    pub popover_below: bool,
    pub show_use_default: bool,
    pub show_footer: bool,
}

impl PickerPresentation {
    pub(crate) fn session() -> Self {
        Self {
            agent_option_prefix: "agent-option-".to_owned(),
            model_option_prefix: "model-option-".to_owned(),
            default_model_option: None,
            multiplier_prefix: Some("model-multiplier-".to_owned()),
            rail: PickerRail::Preview,
            popover_below: false,
            show_use_default: true,
            show_footer: true,
        }
    }

    pub(crate) fn form(ids: PickerFieldIds) -> Self {
        Self {
            agent_option_prefix: ids.agent_option_prefix,
            model_option_prefix: ids.model_option_prefix,
            default_model_option: Some(ids.default_model_option),
            multiplier_prefix: ids.multiplier_prefix,
            rail: PickerRail::CommitClose,
            popover_below: true,
            show_use_default: false,
            show_footer: false,
        }
    }

    /// Settings new-session defaults: one composite select for agent, model
    /// and thinking level, matching the composer picker's panel.
    pub(crate) fn settings_defaults(ids: PickerFieldIds) -> Self {
        Self {
            agent_option_prefix: ids.agent_option_prefix,
            model_option_prefix: ids.model_option_prefix,
            default_model_option: Some(ids.default_model_option),
            multiplier_prefix: ids.multiplier_prefix,
            rail: PickerRail::CommitKeepOpen,
            popover_below: true,
            show_use_default: true,
            show_footer: true,
        }
    }
}

pub(crate) fn model_title(model: &ModelInfo) -> String {
    if model.name.is_empty() {
        model.id.clone()
    } else {
        model.name.clone()
    }
}

fn model_option_row(
    model: &ModelInfo,
    test_id: String,
    badge_test_id: Option<String>,
    selected: impl Fn() -> bool + 'static,
    trailing: Option<Box<dyn Fn() -> Option<AnyElement>>>,
) -> OptionRow {
    let mut row = OptionRow::new(test_id, model_title(model)).selected(selected);
    if let Some(multiplier) = model.credit_multiplier.clone() {
        let id = badge_test_id.unwrap_or_else(|| format!("model-multiplier-{multiplier}"));
        row = row.badge_with_test_id(id, multiplier);
    }
    if let Some(trailing) = trailing {
        row = row.trailing(trailing);
    }
    row
}

/// The shared Agent/Model picker used by Settings defaults, bot/automation
/// editors and the composer. Form fields and the composer pass the same
/// source abstraction and the same panel/option rows; only the presentation
/// flags and trigger differ.
pub(crate) fn agent_model_picker<S: AgentModelSource>(
    source: S,
    open: Signal<bool>,
    trigger: impl IntoElement,
    presentation: PickerPresentation,
) -> impl IntoElement {
    let popover_below = presentation.popover_below;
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
                    source.ensure_models_on_open();
                }
            }
        })
        .placement(if popover_below {
            Placement::Bottom
        } else {
            Placement::Top
        })
        .align(if popover_below {
            Align::Start
        } else {
            Align::End
        })
        .offset(if popover_below {
            Points(4.0)
        } else {
            Points(8.0)
        })
        .margin(Points(8.0))
        .test_id("session-config-popover")
        .trigger(trigger)
        .child(dynamic(move || {
            if open.get() {
                combined_panel(source, open, presentation.clone()).into_element()
            } else {
                view().into_element()
            }
        }))
}

fn picker_divider() -> impl IntoElement {
    view()
        .w_full()
        .h(px(1.0))
        .my(px(6.0))
        .bg(move || theme().border.opacity(0.45))
}

fn agent_matches(kind: ProviderKind, query: &str) -> bool {
    kind.display_name().to_lowercase().contains(query) || kind.as_str().contains(query)
}

fn model_matches(model: &ModelInfo, query: &str) -> bool {
    model_title(model).to_lowercase().contains(query) || model.key().to_lowercase().contains(query)
}

fn draft_pane_height() -> Points {
    px((window().height.0 * 0.36).clamp(156.0, 270.0))
}

fn combined_panel<S: AgentModelSource>(
    source: S,
    open: Signal<bool>,
    presentation: PickerPresentation,
) -> impl IntoElement {
    let rail = presentation.rail;
    let show_use_default = presentation.show_use_default;
    let show_footer = presentation.show_footer;
    let agent_prefix = presentation.agent_option_prefix;
    let model_prefix = presentation.model_option_prefix;
    let default_model_option = presentation.default_model_option;
    let multiplier_prefix = presentation.multiplier_prefix;
    let query = linked_signal(move || open.with(|_| String::new()));
    let preview = linked_signal(move || open.with(|_| None::<ProviderKind>));
    let filter = computed(move || query.with(|q| q.trim().to_lowercase()));
    let provider = computed(move || source.agent());
    let started = computed(move || source.started());
    let matches = computed(move || {
        let q = filter.get();
        let kind = provider.get();
        let store = source.store();
        let mut kinds = store.agents_signal().with(|agents| {
            agents
                .iter()
                .filter(|agent| !started.get() && store.is_status_selectable(agent))
                .map(|agent| agent.kind)
                .collect::<Vec<_>>()
        });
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
                    has_match(&source.models_for(k))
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
                        agent_rail(
                            source,
                            agents,
                            matches,
                            visible,
                            agent_prefix.clone(),
                            move |kind| {
                                hovered_model.set(None);
                                match rail {
                                    PickerRail::Preview => {
                                        preview.set(Some(kind));
                                        results.scroll_to_offset(px(0.0), false);
                                        if kind != provider.get_untracked() {
                                            source.ensure_models(kind);
                                        }
                                    }
                                    PickerRail::CommitClose => {
                                        if source.select_agent(kind) {
                                            open.set(false);
                                        }
                                    }
                                    PickerRail::CommitKeepOpen => {
                                        if source.select_agent(kind) {
                                            preview.set(Some(kind));
                                            results.scroll_to_offset(px(0.0), false);
                                        }
                                    }
                                }
                            },
                        )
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
                    model_pane(
                        source,
                        kind,
                        filter,
                        open,
                        hovered_model,
                        results,
                        model_prefix.clone(),
                        multiplier_prefix.clone(),
                        default_model_option.clone(),
                        show_use_default,
                    )
                    .into_element()
                }))),
        )
        .child(when(
            move || show_footer,
            move || {
                view().w_full().child(picker_divider()).child({
                    let loading = computed(move || {
                        source.store().agent_model_catalog(provider.get()).loading
                    });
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
                                let catalog = source.store().agent_model_catalog(provider.get());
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
                                if source
                                    .store()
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
                                    .on_press(move || {
                                        source
                                            .store()
                                            .refresh_agent_models(provider.get_untracked())
                                    })
                                    .into_element(),
                                ),
                        )
                        .child({
                            let manage_label =
                                move || tr("Manage agents…", "管理智能体…").to_owned();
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
                                        source.store().open_settings_at(SettingsTab::Agents);
                                    })
                                    .into_element(),
                                )
                        })
                })
            },
        ))
}

fn agent_rail<S: AgentModelSource>(
    _source: S,
    agents: ElementRef,
    matches: Memo<Vec<ProviderKind>>,
    visible: Memo<Option<ProviderKind>>,
    agent_prefix: String,
    browse: impl Fn(ProviderKind) + Copy + 'static,
) -> impl IntoElement {
    scroll()
        .test_id("agent-section")
        .element_ref(&agents)
        .flex_none()
        .w(px(AGENT_RAIL_WIDTH))
        .h(draft_pane_height())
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
                                    format!("{agent_prefix}{}", kind.as_str()),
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

#[allow(clippy::too_many_arguments)]
fn model_pane<S: AgentModelSource>(
    source: S,
    kind: ProviderKind,
    filter: Memo<String>,
    open: Signal<bool>,
    hovered_model: LinkedSignal<Option<String>>,
    results: ElementRef,
    model_prefix: String,
    multiplier_prefix: Option<String>,
    default_model_option: Option<String>,
    show_use_default: bool,
) -> impl IntoElement {
    let active = computed(move || source.agent() == kind);
    let started = source.started();
    let models = computed(move || {
        let q = filter.get();
        let all = agent_matches(kind, &q);
        source
            .models_for(kind)
            .into_iter()
            .filter(|model| all || model_matches(model, &q))
            .collect::<Vec<_>>()
    });
    let loading = computed(move || source.models_loading(kind) || !source.models_loaded(kind));
    let has_default_model = default_model_option.is_some();
    let default_model_id = default_model_option.clone();
    view()
        .w_full()
        .when(!started, |pane| pane.h(draft_pane_height()))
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
                .child(when(
                    move || {
                        show_use_default && !active.get() && filter.with(|q| agent_matches(kind, q))
                    },
                    move || {
                        Button::new(crate::i18n::use_default_model)
                            .test_id("session-config-use-default")
                            .size(ControlSize::Sm)
                            .tone(ButtonTone::Ghost)
                            .on_press(move || {
                                if source.use_default_model(kind) {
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
                    view()
                        .w_full()
                        .pr(px(MODEL_SCROLLBAR_GUTTER))
                        .child(when(move || has_default_model, {
                            let default_model_id = default_model_id.clone();
                            move || {
                                let id = default_model_id.clone().unwrap_or_default();
                                combined_default_model_option(source, kind, open, hovered_model, id)
                            }
                        }))
                        .child(each(models, |model: &ModelInfo| model.key(), {
                            let model_prefix = model_prefix.clone();
                            let multiplier_prefix = multiplier_prefix.clone();
                            move |model, _| {
                                combined_model_option(
                                    source,
                                    kind,
                                    model,
                                    open,
                                    hovered_model,
                                    model_prefix.clone(),
                                    multiplier_prefix.clone(),
                                )
                            }
                        }))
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

fn effort_flyout_side(x: Points, row_width: Points) -> Placement {
    if x < row_width * 0.5 {
        Placement::Left
    } else {
        Placement::Right
    }
}

fn effort_flyout_offset(side: Placement, started: bool) -> Points {
    let inset = match side {
        Placement::Right => MODEL_SCROLLBAR_GUTTER,
        Placement::Left if !started => AGENT_RAIL_WIDTH + AGENT_RAIL_GAP,
        _ => 0.0,
    };
    px(inset + PICKER_PADDING + 1.0 + 6.0)
}

fn model_effort_trailing<S, G>(
    source: S,
    kind: ProviderKind,
    model: G,
    key: &str,
    hovered_model: LinkedSignal<Option<String>>,
    side: Signal<Placement>,
) -> Option<AnyElement>
where
    S: AgentModelSource,
    G: Fn() -> ModelInfo + Copy + 'static,
{
    if matches!(
        source.effort_menu_state(kind, &model()),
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
                    match source.effort_summary(kind, &model()) {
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
                let current = model();
                if matches!(
                    source.effort_menu_state(kind, &current),
                    EffortMenuState::Unavailable
                ) {
                    return;
                }
                // Keyboard and touch activation have no preceding mouse move.
                side.set(Placement::Right);
                hovered_model.set(Some(press_key.clone()));
                source.prepare_effort(kind, &current);
            })
            .child(when(
                move || source.effort_summary(kind, &model()).is_some(),
                move || {
                    text(move || source.effort_summary(kind, &model()).unwrap_or_default())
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

fn model_effort_option<S, G>(
    source: S,
    kind: ProviderKind,
    model: G,
    choice: ReadSignal<EffortChoice>,
    open: Signal<bool>,
    hovered_model: LinkedSignal<Option<String>>,
) -> AnyElement
where
    S: AgentModelSource,
    G: Fn() -> ModelInfo + Copy + 'static,
{
    let initial = choice.get_untracked();
    let test_id = match &initial.value {
        Some(id) => format!("effort-option-{id}"),
        None => "effort-option-default".to_owned(),
    };
    OptionRow::new(test_id, initial.label)
        .selected(move || {
            let current = model();
            let value = choice.get().value;
            source.effort_selected(kind, &current, value.as_deref())
        })
        .on_press(move || {
            let chosen = model();
            let value = choice.get_untracked().value;
            if source.choose_effort(kind, &chosen, value) {
                hovered_model.set(None);
                open.set(false);
            }
        })
        .into_element()
}

fn model_effort_menu<S, G>(
    source: S,
    kind: ProviderKind,
    model: G,
    key: &str,
    open: Signal<bool>,
    hovered_model: LinkedSignal<Option<String>>,
) -> impl IntoElement
where
    S: AgentModelSource,
    G: Fn() -> ModelInfo + Copy + 'static,
{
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
                    text(move || model().name)
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(13.0))
                        .text_color(move || theme().muted_foreground)
                        .truncate(),
                ),
        )
        .child(dynamic(move || {
            let current = model();
            match source.effort_menu_state(kind, &current) {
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
                            model_effort_option(source, kind, model, choice, open, hovered_model)
                        },
                    ))
                    .into_element(),
            }
        }))
}

#[allow(clippy::too_many_arguments)]
fn combined_option_row<S, G>(
    source: S,
    kind: ProviderKind,
    model: G,
    initial: &ModelInfo,
    effort_key: &str,
    test_id: String,
    badge_id: Option<String>,
    open: Signal<bool>,
    hovered_model: LinkedSignal<Option<String>>,
    selected: impl Fn() -> bool + 'static,
    on_press: impl Fn() + 'static,
) -> AnyElement
where
    S: AgentModelSource,
    G: Fn() -> ModelInfo + Copy + 'static,
{
    let row_width = stored(Points::ZERO);
    let pointer_half = stored(None::<Placement>);
    let side = signal(Placement::Right);
    let track_pointer = move |event: &MouseEvent| {
        let half = effort_flyout_side(event.position.x, row_width.get());
        if pointer_half.replace(Some(half)) != Some(half) {
            side.set(half);
        }
    };
    let trailing_key = effort_key.to_owned();
    let effort_key_owned = effort_key.to_owned();
    let row = model_option_row(
        initial,
        test_id,
        badge_id,
        selected,
        Some(Box::new(move || {
            model_effort_trailing(source, kind, model, &trailing_key, hovered_model, side)
        })),
    )
    .on_press(on_press);
    let row_element = row.into_element();
    if !source.effort_available(kind, initial) {
        return row_element;
    }
    let open_key = effort_key_owned.clone();
    let close_key = effort_key_owned.clone();
    let menu_key = effort_key_owned.clone();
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
        .offset(move || effort_flyout_offset(side.get(), source.started()))
        .margin(Points(8.0))
        .on_position(move |event: &HoverCardEvent| {
            if let HoverCardEvent::Position(placement, ..) = event {
                side.set(*placement);
            }
        })
        .on_open_change(move |event: &HoverCardEvent| {
            if let HoverCardEvent::OpenChange(next, _) = event {
                if *next {
                    let current = model();
                    if source.effort_available(kind, &current) {
                        hovered_model.set(Some(close_key.clone()));
                        source.prepare_effort(kind, &current);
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
            source,
            kind,
            model,
            &menu_key,
            open,
            hovered_model,
        ))
        .into_element()
}

fn combined_model_option<S: AgentModelSource>(
    source: S,
    kind: ProviderKind,
    model: ReadSignal<ModelInfo>,
    open: Signal<bool>,
    hovered_model: LinkedSignal<Option<String>>,
    model_prefix: String,
    multiplier_prefix: Option<String>,
) -> AnyElement {
    let initial = model.get_untracked();
    let active = kind == source.agent();
    let key = if active {
        initial.key()
    } else {
        format!("{}:{}", kind.as_str(), initial.key())
    };
    let test_id = format!("{model_prefix}{key}");
    let badge_id = initial.credit_multiplier.as_ref().and_then(|_| {
        multiplier_prefix
            .as_ref()
            .map(|prefix| format!("{prefix}{key}"))
    });
    let getter = move || model.get();
    let selected_getter = getter;
    let selected = move || {
        source.agent() == kind
            && source
                .model()
                .is_some_and(|current| current.same_model(&selected_getter()))
    };
    let press_getter = getter;
    let press = move || {
        let chosen = press_getter();
        if source.select_model(kind, Some(chosen)) {
            hovered_model.set(None);
            open.set(false);
        }
    };
    combined_option_row(
        source,
        kind,
        getter,
        &initial,
        &key,
        test_id,
        badge_id,
        open,
        hovered_model,
        selected,
        press,
    )
}

fn combined_default_model_option<S: AgentModelSource>(
    source: S,
    kind: ProviderKind,
    open: Signal<bool>,
    hovered_model: LinkedSignal<Option<String>>,
    test_id: String,
) -> AnyElement {
    let initial = ModelInfo {
        id: String::new(),
        provider: None,
        name: tr("Default", "默认").to_owned(),
        resolved: None,
        context_window: None,
        credit_multiplier: None,
        reasoning_efforts: Vec::new(),
        default_effort: None,
        is_default: false,
    };
    let default_signal = signal(initial.clone());
    let getter = move || default_signal.get();
    let selected = move || source.model().is_none();
    let press = move || {
        let kind = source.agent();
        if source.select_model(kind, None) {
            hovered_model.set(None);
            open.set(false);
        }
    };
    combined_option_row(
        source,
        kind,
        getter,
        &initial,
        "__default__",
        test_id,
        None,
        open,
        hovered_model,
        selected,
        press,
    )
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
