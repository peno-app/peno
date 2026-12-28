//! Composer selectors: shared agent/model picker and permission mode.

use super::*;
use crate::agent::events::PermissionMode;
use crate::agent::provider::{self, ProviderKind};
use crate::ui::controls::{
    CHEVRON_DOWN_ICON, OptionRow, QUIET_TRIGGER_FONT_SIZE, QUIET_TRIGGER_HEIGHT,
    QUIET_TRIGGER_PADDING_X, QUIET_TRIGGER_RADIUS, SelectTriggerTone, app_select, control_icon,
    quiet_trigger, select_trigger,
};
use crate::ui::labels::{permission_mode_description, permission_mode_label};
use crate::ui::pickers::{AgentModelSource, EffortMenuState, PickerPresentation};
use peno_daemon::state::effort_map_key;

#[derive(Clone, Copy)]
struct SessionModelSource {
    store: Store,
    session: SessionModel,
}

impl AgentModelSource for SessionModelSource {
    fn store(self) -> Store {
        self.store
    }

    fn agent(self) -> ProviderKind {
        self.session.meta.with(|meta| meta.provider)
    }

    fn model(self) -> Option<ModelInfo> {
        self.session.meta.with(|meta| meta.model.clone())
    }

    fn started(self) -> bool {
        self.session.meta.with(|meta| meta.started)
    }

    fn models_for(self, kind: ProviderKind) -> Vec<ModelInfo> {
        if self.agent() == kind {
            self.session.models.with(|models| models.clone())
        } else {
            self.store
                .agent_models_signal()
                .with(|catalogs| catalogs.get(&kind).map(|c| c.models.clone()).unwrap_or_default())
        }
    }

    fn models_loaded(self, kind: ProviderKind) -> bool {
        if self.agent() == kind {
            self.session.models_loaded.get()
        } else {
            self.store
                .agent_models_signal()
                .with(|catalogs| catalogs.get(&kind).is_some_and(|c| c.loaded))
        }
    }

    fn models_loading(self, kind: ProviderKind) -> bool {
        self.store
            .agent_models_signal()
            .with(|catalogs| catalogs.get(&kind).is_some_and(|c| c.loading))
            || (self.agent() == kind && !self.session.models_loaded.get())
    }

    fn select_agent(self, kind: ProviderKind) -> bool {
        activate_provider(self.store, self.session, kind)
    }

    fn select_model(self, kind: ProviderKind, model: Option<ModelInfo>) -> bool {
        let Some(model) = model else {
            return self.use_default_model(kind);
        };
        if !activate_provider(self.store, self.session, kind) {
            return false;
        }
        self.store.set_session_model(self.session.id, model);
        true
    }

    fn use_default_model(self, kind: ProviderKind) -> bool {
        activate_provider(self.store, self.session, kind)
    }

    fn ensure_models(self, kind: ProviderKind) {
        self.store.ensure_agent_models_loaded(kind);
    }

    fn ensure_models_on_open(self) {
        self.store.ensure_models_loaded(self.session.id);
    }

    fn effort_menu_state(self, kind: ProviderKind, model: &ModelInfo) -> EffortMenuState {
        model_effort_menu_state(self.store, self.session, kind, model)
    }

    fn effort_summary(self, kind: ProviderKind, model: &ModelInfo) -> Option<String> {
        model_effort_summary(self.store, self.session, kind, model)
    }

    fn effort_selected(
        self,
        kind: ProviderKind,
        model: &ModelInfo,
        value: Option<&str>,
    ) -> bool {
        selected_effort_for_model(self.store, self.session, kind, model)
            == value.map(str::to_owned)
    }

    fn choose_effort(
        self,
        kind: ProviderKind,
        model: &ModelInfo,
        value: Option<String>,
    ) -> bool {
        if !activate_provider(self.store, self.session, kind) {
            return false;
        }
        self.store
            .set_session_model_effort(self.session.id, model.clone(), value);
        true
    }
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
    let source = SessionModelSource { store, session };
    crate::ui::pickers::agent_model_picker(
        source,
        open,
        session_config_trigger(session, open),
        PickerPresentation::session(),
    )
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

fn selected_effort_for_model(
    store: Store,
    session: SessionModel,
    kind: ProviderKind,
    model: &ModelInfo,
) -> Option<String> {
    if option_is_current(session, kind, model) {
        return session.effort.with(|state| state.selected.clone());
    }
    let key = effort_map_key(kind, model);
    match session
        .effort_by_model
        .with(|efforts| efforts.get(&key).cloned())
    {
        Some(recorded) => recorded,
        None => {
            let fallback = fallback_model_effort(store, session, kind);
            match model_effort_menu_state(store, session, kind, model) {
                EffortMenuState::Ready { options, .. } => {
                    fallback.filter(|id| options.iter().any(|option| option.id == *id))
                }
                _ => None,
            }
        }
    }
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

