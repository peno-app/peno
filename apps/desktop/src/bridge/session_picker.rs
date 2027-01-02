//! Session-specific agent, model, thinking level and permission selection for
//! the composer, exposed to the TSX picker.

use nsh_core::element::computed;
use nsh_core::prelude::*;

use super::models::{AgentCatalog, LevelChoice, ModelRow, PermissionChoice, Thinking};
use super::store;
use crate::agent::events::{EffortOption, ModelInfo, PermissionMode};
use crate::agent::provider::{self, ProviderKind};
use crate::i18n::{chinese, tr};
use crate::state::{SessionModel, Store};

/// Everything the composer's session picker needs.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct SessionPickerState {
    /// A session is active.
    pub active: bool,
    /// The agent is locked after the first send.
    pub started: bool,
    /// Provider id of the active session.
    pub agent: String,
    /// Selected model key; empty is the provider default.
    pub model: String,
    /// Trigger label: "Model · Effort".
    pub label: String,
    /// Full accessible label for the trigger.
    pub accessible_label: String,
    /// Current permission mode.
    pub permission: String,
    /// Short permission label for the trigger.
    pub permission_label: String,
    /// Full accessible label for the permission trigger.
    pub permission_accessible_label: String,
    /// Permission modes offered for the active agent.
    pub permission_modes: Vec<PermissionChoice>,
    /// String status of the active agent's model catalog.
    pub models_status: String,
    /// Models are currently loading or refreshing.
    pub models_loading: bool,
    /// Every agent and its session-specific model/effort rows.
    pub agents: Vec<AgentCatalog>,
}

#[derive(Clone, PartialEq)]
enum EffortMenu {
    Ready {
        options: Vec<EffortOption>,
        allow_default: bool,
    },
    Loading,
    Unavailable,
}

fn effort_label(id: &str, fallback: Option<&str>) -> String {
    peno_chat_presentation::effort_label(id, fallback, chinese())
}

fn effort_choices(options: Vec<EffortOption>, allow_default: bool) -> Vec<LevelChoice> {
    let mut choices = Vec::new();
    if allow_default {
        choices.push(LevelChoice {
            value: String::new(),
            label: tr("Default", "默认").to_owned(),
        });
    }
    choices.extend(options.into_iter().map(|option| LevelChoice {
        label: effort_label(&option.id, Some(&option.label)),
        value: option.id,
    }));
    choices
}

fn same_model(current: &ModelInfo, option: &ModelInfo) -> bool {
    current.same_model(option)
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

fn effort_menu_state(
    store: Store,
    session: SessionModel,
    kind: ProviderKind,
    model: &ModelInfo,
) -> EffortMenu {
    let key = model.key();
    if option_is_current(session, kind, model) {
        let state = session.effort.get();
        if !state.options.is_empty() {
            return EffortMenu::Ready {
                options: state.options,
                allow_default: state.allow_default,
            };
        }
        if provider::provider(kind).effort_tracks_model_config() {
            let catalog = store.agent_model_catalog(kind);
            return match catalog.model_efforts.get(&key) {
                Some(Some(options)) if options.is_empty() => EffortMenu::Unavailable,
                _ => EffortMenu::Loading,
            };
        }
        return EffortMenu::Unavailable;
    }
    if kind == ProviderKind::Codex {
        if model.reasoning_efforts.is_empty() {
            return EffortMenu::Unavailable;
        }
        return EffortMenu::Ready {
            options: model.reasoning_efforts.clone(),
            allow_default: true,
        };
    }
    let catalog = store.agent_model_catalog(kind);
    if provider::provider(kind).effort_tracks_model_config() {
        if !model.reasoning_efforts.is_empty() {
            return EffortMenu::Ready {
                options: model.reasoning_efforts.clone(),
                allow_default: false,
            };
        }
        if let Some(entry) = catalog.model_efforts.get(&key) {
            return match entry {
                Some(options) if options.is_empty() => EffortMenu::Unavailable,
                Some(options) => EffortMenu::Ready {
                    options: options.clone(),
                    allow_default: catalog.effort_allow_default,
                },
                None => EffortMenu::Loading,
            };
        }
        if model.is_default && !catalog.efforts.is_empty() {
            return EffortMenu::Ready {
                options: catalog.efforts.clone(),
                allow_default: catalog.effort_allow_default,
            };
        }
        return EffortMenu::Loading;
    }
    let options = store.agent_model_effort_options(kind, Some(model));
    if options.is_empty() {
        return EffortMenu::Unavailable;
    }
    let allow_default = if matches!(kind, ProviderKind::Claude | ProviderKind::Pi) {
        provider::provider(kind)
            .default_effort_state()
            .allow_default
    } else {
        catalog.effort_allow_default
    };
    EffortMenu::Ready {
        options,
        allow_default,
    }
}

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

fn effort_summary(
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
    let key = peno_daemon_api::state::types::effort_map_key(kind, model);
    let recorded = session
        .effort_by_model
        .with(|efforts| efforts.get(&key).cloned())?;
    match recorded {
        Some(id) => match effort_menu_state(store, session, kind, model) {
            EffortMenu::Ready {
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
                effort_menu_state(store, session, kind, model),
                EffortMenu::Ready {
                    allow_default: true,
                    ..
                }
            );
            allow_default.then(|| tr("Default", "默认").to_owned())
        }
    }
}

fn selected_effort_for_model(
    store: Store,
    session: SessionModel,
    kind: ProviderKind,
    model: &ModelInfo,
) -> Option<String> {
    if option_is_current(session, kind, model) {
        return session.effort.with(|state| state.selected.clone());
    }
    let key = peno_daemon_api::state::types::effort_map_key(kind, model);
    match session
        .effort_by_model
        .with(|efforts| efforts.get(&key).cloned())
    {
        Some(recorded) => recorded,
        None => {
            let fallback = fallback_model_effort(store, session, kind);
            match effort_menu_state(store, session, kind, model) {
                EffortMenu::Ready { options, .. } => {
                    fallback.filter(|id| options.iter().any(|option| option.id == *id))
                }
                _ => None,
            }
        }
    }
}

fn session_thinking(
    store: Store,
    session: SessionModel,
    kind: ProviderKind,
    model: &ModelInfo,
) -> Thinking {
    let menu = effort_menu_state(store, session, kind, model);
    let state = match &menu {
        EffortMenu::Loading => "loading",
        EffortMenu::Unavailable => "unavailable",
        EffortMenu::Ready { .. } => "ready",
    };
    let (options, allow_default) = match menu {
        EffortMenu::Ready {
            options,
            allow_default,
        } => (options, allow_default),
        _ => (Vec::new(), false),
    };
    let summary = effort_summary(store, session, kind, model).unwrap_or_default();
    let selected = selected_effort_for_model(store, session, kind, model).unwrap_or_default();
    let mut choices = effort_choices(options, allow_default);
    if !choices.iter().any(|choice| choice.value == selected) {
        choices.insert(
            0,
            LevelChoice {
                value: selected.clone(),
                label: summary.clone(),
            },
        );
    }
    Thinking {
        state: state.to_owned(),
        options: choices,
        selected,
        summary,
    }
}

fn model_name(model: &ModelInfo) -> String {
    if model.name.is_empty() {
        model.id.clone()
    } else {
        model.name.clone()
    }
}

fn model_row(
    store: Store,
    session: SessionModel,
    kind: ProviderKind,
    model: &ModelInfo,
) -> ModelRow {
    let (levels, levels_known) = {
        let options = store
            .agent_model_effort_options(kind, Some(model))
            .into_iter()
            .map(|option| LevelChoice {
                label: effort_label(&option.id, Some(&option.label)),
                value: option.id,
            })
            .collect();
        (
            options,
            store.agent_model_effort_options_known(kind, Some(model)),
        )
    };
    ModelRow {
        key: model.key(),
        name: model_name(model),
        multiplier: model.credit_multiplier.clone(),
        thinking: session_thinking(store, session, kind, model),
        levels,
        levels_known,
    }
}

fn session_agent_catalog(store: Store, session: SessionModel, kind: ProviderKind) -> AgentCatalog {
    let catalog = store.agent_model_catalog(kind);
    let (models, loaded, loading) = if session.meta.with(|meta| meta.provider) == kind {
        (
            session.models.with(|list| list.clone()),
            session.models_loaded.get(),
            !session.models_loaded.get(),
        )
    } else {
        (catalog.models.clone(), catalog.loaded, catalog.loading)
    };
    AgentCatalog {
        kind: kind.as_str().to_owned(),
        name: kind.display_name().to_owned(),
        icon: peno_provider_icons::svg(kind.as_str())
            .expect("every ProviderKind has a bundled provider icon")
            .to_owned(),
        selectable: store.agents_signal().with(|list| {
            list.iter()
                .any(|s| s.kind == kind && store.is_status_selectable(s))
        }),
        models: models
            .iter()
            .map(|model| model_row(store, session, kind, model))
            .collect(),
        fallback: ModelRow {
            key: String::new(),
            name: tr("Default", "默认").to_owned(),
            multiplier: None,
            thinking: Thinking {
                state: "unavailable".to_owned(),
                options: Vec::new(),
                selected: String::new(),
                summary: String::new(),
            },
            levels: Vec::new(),
            levels_known: true,
        },
        loaded,
        loading,
        failed: catalog.last_error.is_some(),
        permission_modes: provider::provider(kind)
            .permission_modes()
            .iter()
            .map(|mode| PermissionChoice {
                value: mode.as_str().to_owned(),
                label: peno_chat_presentation::permission_mode_label(mode.as_str(), chinese()),
                description: peno_chat_presentation::permission_mode_description(
                    mode.as_str(),
                    chinese(),
                ),
                danger: mode.as_str() == "full-access",
            })
            .collect(),
        default_permission: store.default_permission_mode_for(kind).as_str().to_owned(),
    }
}

fn short_permission_label(mode: PermissionMode) -> String {
    match mode {
        PermissionMode::Ask => tr("Ask", "询问").to_owned(),
        PermissionMode::AcceptEdits => tr("Accept edits", "允许编辑").to_owned(),
        PermissionMode::Auto => tr("Auto", "自动").to_owned(),
        PermissionMode::FullAccess => {
            peno_chat_presentation::permission_mode_label(mode.as_str(), chinese()).to_owned()
        }
    }
}

fn model_display_name(model: &ModelInfo) -> String {
    match &model.credit_multiplier {
        Some(multiplier) => format!("{} · {multiplier}", model.name),
        None => model.name.clone(),
    }
}

fn current_model_label(session: SessionModel) -> String {
    let meta = session.meta.get();
    match &meta.model {
        Some(current) => session
            .models
            .get()
            .iter()
            .find(|option| same_model(current, option))
            .map(model_display_name)
            .unwrap_or_else(|| model_display_name(current)),
        None => tr("Default", "默认").to_owned(),
    }
}

fn selected_effort_label(effort: &crate::agent::events::EffortState) -> String {
    match &effort.selected {
        Some(id) => effort
            .options
            .iter()
            .find(|option| option.id == *id)
            .map(|option| effort_label(&option.id, Some(&option.label)))
            .unwrap_or_else(|| effort_label(id, None)),
        None => tr("Default", "默认").to_owned(),
    }
}

fn session_config_label(session: SessionModel) -> String {
    let model = current_model_label(session);
    let effort = session.effort.with(|state| {
        if state.options.is_empty() {
            return None;
        }
        let label = selected_effort_label(state);
        (state.selected.is_some() || label != tr("Default", "默认")).then_some(label)
    });
    match effort {
        Some(effort) => format!("{model} · {effort}"),
        None => model,
    }
}

fn session_accessible_label(session: SessionModel) -> String {
    let meta = session.meta.get();
    let thinking = session.effort.with(selected_effort_label);
    format!(
        "{}: {}, {}: {}, {}: {}",
        tr("Agent", "智能体"),
        meta.provider.display_name(),
        tr("Model", "模型"),
        current_model_label(session),
        tr("Thinking", "思考程度"),
        thinking,
    )
}

fn empty_state() -> SessionPickerState {
    SessionPickerState {
        active: false,
        started: false,
        agent: String::new(),
        model: String::new(),
        label: String::new(),
        accessible_label: String::new(),
        permission: String::new(),
        permission_label: String::new(),
        permission_accessible_label: String::new(),
        permission_modes: Vec::new(),
        models_status: String::new(),
        models_loading: false,
        agents: Vec::new(),
    }
}

fn with_session(command: impl FnOnce(Store, SessionModel)) {
    let store = store();
    if let Some(session) = store.active_session() {
        command(store, session);
    }
}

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

fn with_kind(kind: &str, command: impl FnOnce(Store, ProviderKind)) {
    if let Some(kind) = ProviderKind::from_name(kind) {
        command(store(), kind);
    }
}

fn find_model(store: Store, kind: ProviderKind, key: &str) -> Option<ModelInfo> {
    super::models::find_model(store, kind, key)
}

/// Composer agent/model/effort/permission state and commands.
#[module]
pub struct SessionPicker;

#[module]
impl SessionPicker {
    /// The active session's picker state.
    pub fn state(_cx: &mut ModuleCx) -> Memo<SessionPickerState> {
        let store = store();
        computed(move || {
            let Some(session) = store.active_session() else {
                return empty_state();
            };
            let meta = session.meta.get();
            let kind = meta.provider;
            let catalog = store.agent_model_catalog(kind);
            let models_status = if catalog.loading {
                tr("Refreshing models…", "正在刷新模型…").to_owned()
            } else if catalog.last_error.is_some() {
                tr("Refresh failed", "刷新失败").to_owned()
            } else if catalog.loaded {
                format!("{} {}", catalog.models.len(), tr("models", "个模型"))
            } else {
                String::new()
            };
            SessionPickerState {
                active: true,
                started: meta.started,
                agent: kind.as_str().to_owned(),
                model: meta.model.as_ref().map_or_else(String::new, ModelInfo::key),
                label: session_config_label(session),
                accessible_label: session_accessible_label(session),
                permission: meta.permission_mode.as_str().to_owned(),
                permission_label: short_permission_label(meta.permission_mode),
                permission_accessible_label: format!(
                    "{}: {}",
                    tr("Permissions", "权限"),
                    peno_chat_presentation::permission_mode_label(
                        meta.permission_mode.as_str(),
                        chinese()
                    )
                ),
                permission_modes: session.permission_modes.with(|modes| {
                    modes
                        .iter()
                        .copied()
                        .map(|mode| PermissionChoice {
                            value: mode.as_str().to_owned(),
                            label: short_permission_label(mode),
                            description: peno_chat_presentation::permission_mode_description(
                                mode.as_str(),
                                chinese(),
                            )
                            .to_owned(),
                            danger: mode == PermissionMode::FullAccess,
                        })
                        .collect()
                }),
                models_status,
                models_loading: catalog.loading || !catalog.loaded,
                agents: provider::ALL_PROVIDERS
                    .iter()
                    .map(|&provider| session_agent_catalog(store, session, provider))
                    .collect(),
            }
        })
    }

    /// Loads an agent's model catalog.
    pub fn ensure(kind: String, _cx: &mut ModuleCx) {
        with_kind(&kind, |store, kind| store.ensure_agent_models_loaded(kind));
    }

    /// Loads thinking levels for a model; empty is the default row.
    pub fn ensure_thinking(kind: String, model: String, _cx: &mut ModuleCx) {
        with_kind(&kind, |store, kind| {
            let row = find_model(store, kind, &model);
            with_session(|store, session| {
                let Some(target) = row.as_ref() else { return };
                let current = session.meta.with(|meta| meta.provider);
                if current != kind
                    || matches!(
                        effort_menu_state(store, session, kind, target),
                        EffortMenu::Loading
                    )
                {
                    store.ensure_agent_model_efforts_loaded(kind, target);
                }
            });
        });
    }

    /// Lists an agent's models again.
    pub fn refresh(kind: String, _cx: &mut ModuleCx) {
        with_kind(&kind, |store, kind| store.refresh_agent_models(kind));
    }

    /// Switches the active draft session to another agent.
    pub fn select_agent(kind: String, _cx: &mut ModuleCx) {
        with_kind(&kind, |_store, kind| {
            with_session(|store, session| {
                activate_provider(store, session, kind);
            });
        });
    }

    /// Picks a model for an agent, switching the agent when needed.
    pub fn select_model(kind: String, model: String, _cx: &mut ModuleCx) {
        with_kind(&kind, |_store, kind| {
            with_session(|store, session| {
                if !activate_provider(store, session, kind) {
                    return;
                }
                // Empty key keeps the provider default model.
                if let Some(row) = find_model(store, kind, &model) {
                    store.set_session_model(session.id, row);
                }
            });
        });
    }

    /// Keeps an agent and clears its explicit model choice.
    pub fn select_default_model(kind: String, _cx: &mut ModuleCx) {
        with_kind(&kind, |_store, kind| {
            with_session(|store, session| {
                activate_provider(store, session, kind);
            });
        });
    }

    /// Picks a thinking level for one model.
    pub fn select_thinking(kind: String, model: String, level: String, _cx: &mut ModuleCx) {
        with_kind(&kind, |_store, kind| {
            with_session(|store, session| {
                let row = find_model(store, kind, &model);
                let Some(row) = row else { return };
                if !matches!(
                    effort_menu_state(store, session, kind, &row),
                    EffortMenu::Ready { .. }
                ) {
                    return;
                }
                if !activate_provider(store, session, kind) {
                    return;
                }
                store.set_session_model_effort(
                    session.id,
                    row,
                    (!level.is_empty()).then_some(level),
                );
            });
        });
    }

    /// Requests a permission mode for the active session.
    pub fn set_permission(mode: String, _cx: &mut ModuleCx) {
        if let Some(mode) = PermissionMode::from_name(&mode) {
            with_session(|store, session| store.request_session_permission_mode(session.id, mode));
        }
    }

    /// Opens the Agents settings tab.
    pub fn manage_agents(_cx: &mut ModuleCx) {
        store().open_settings_at(crate::state::SettingsTab::Agents);
    }
}
