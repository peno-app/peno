//! The Settings new-session default (agent, model and thinking level). It uses
//! the shared Rust picker, so it moves to TSX together with the composer.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::super::controls::{SelectSize, SelectTriggerTone, provider_icon_view, select_trigger};
use super::super::labels::effort_label;
use crate::agent::events::ModelInfo;
use crate::agent::provider::{self, ProviderKind};
use crate::i18n::tr;
use crate::state::Store;
use crate::ui::pickers::{AgentModelSource, EffortMenuState, PickerFieldIds, PickerPresentation};

pub(super) fn default_config_picker(store: Store) -> impl IntoElement {
    let default = computed(move || store.effective_default_agent());
    let has_agent = computed(move || {
        store
            .agents_signal()
            .with(|list| list.iter().any(|s| store.is_status_selectable(s)))
    });
    effect(move || {
        if has_agent.get() {
            let kind = default.get();
            store.ensure_agent_models_loaded(kind);
            if let Some(model) = store.default_model_for(kind) {
                store.ensure_agent_model_efforts_loaded(kind, &model);
            }
        }
    });
    default_config_select(store, has_agent, default)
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

fn model_label(model: &ModelInfo) -> String {
    match &model.credit_multiplier {
        Some(multiplier) => format!("{} · {multiplier}", model.name),
        None => model.name.clone(),
    }
}
