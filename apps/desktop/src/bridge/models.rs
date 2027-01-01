//! Agent and model catalogs for the shared TSX picker, and the new-session
//! default it edits in Settings.

use nsh_core::element::computed;
use nsh_core::prelude::*;

use super::store;
use crate::agent::events::{EffortOption, ModelInfo};
use crate::agent::provider::{self, ProviderKind};
use crate::i18n::{chinese, tr};
use crate::state::{SettingsTab, Store};

/// One thinking level; an empty `value` is the provider default.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct LevelChoice {
    /// Wire value.
    pub value: String,
    /// Label in the interface language.
    pub label: String,
}

/// The thinking levels offered for one model row.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct Thinking {
    /// `ready`, `loading` or `unavailable`.
    pub state: String,
    /// Levels, the default first.
    pub options: Vec<LevelChoice>,
    /// The chosen value.
    pub selected: String,
    /// Label of the chosen level.
    pub summary: String,
}

/// One model.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct ModelRow {
    /// Stable key; empty is the provider default.
    pub key: String,
    /// Display name.
    pub name: String,
    /// Credit multiplier, when reported.
    pub multiplier: Option<String>,
    /// Thinking levels for this model as the new-session default.
    pub thinking: Thinking,
    /// Levels a dialog offers for this model.
    pub levels: Vec<LevelChoice>,
    /// `levels` is the full list, not one still being probed.
    pub levels_known: bool,
}

/// One permission mode.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct PermissionChoice {
    /// Stored name.
    pub value: String,
    /// Label in the interface language.
    pub label: String,
    /// What the mode allows.
    pub description: String,
    /// The mode skips approvals.
    pub danger: bool,
}

/// One agent and its models.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct AgentCatalog {
    /// Provider id.
    pub kind: String,
    /// Display name.
    pub name: String,
    /// Monochrome SVG mark.
    pub icon: String,
    /// It can start a session.
    pub selectable: bool,
    /// Listed models.
    pub models: Vec<ModelRow>,
    /// The row that leaves the model to the provider.
    pub fallback: ModelRow,
    /// A listing is known.
    pub loaded: bool,
    /// A listing is being fetched.
    pub loading: bool,
    /// The last refresh failed.
    pub failed: bool,
    /// Permission modes this agent supports.
    pub permission_modes: Vec<PermissionChoice>,
    /// The mode new sessions start with.
    pub default_permission: String,
}

/// What the picker shows.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct Catalogs {
    /// Every provider.
    pub agents: Vec<AgentCatalog>,
}

/// The new-session default.
#[derive(Debug, Clone, PartialEq, JsObject)]
pub struct DefaultChoice {
    /// Some agent can start a session.
    pub has_agent: bool,
    /// Provider id.
    pub agent: String,
    /// Chosen model key; empty is the provider default.
    pub model: String,
    /// "Agent · model · thinking".
    pub label: String,
}

pub(super) fn level_label(value: &str, label: &str) -> String {
    peno_chat_presentation::effort_label(value, Some(label).filter(|l| !l.is_empty()), chinese())
}

/// The model a thinking-level choice applies to; the default row stands for the
/// configured default or the provider's own.
fn effort_model(store: Store, kind: ProviderKind, model: Option<&ModelInfo>) -> Option<ModelInfo> {
    if let Some(model) = model {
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

/// `None` while the levels are still being probed.
fn levels(
    store: Store,
    kind: ProviderKind,
    model: Option<&ModelInfo>,
) -> Option<Vec<EffortOption>> {
    let resolved = effort_model(store, kind, model);
    let catalog = store.agent_model_catalog(kind);
    let listed = || {
        let options = store.agent_model_effort_options(kind, resolved.as_ref());
        if options.is_empty() && !catalog.loaded && resolved.is_none() {
            None
        } else {
            Some(options)
        }
    };
    if kind == ProviderKind::Codex || !provider::provider(kind).effort_tracks_model_config() {
        return listed();
    }
    let Some(resolved) = resolved.as_ref() else {
        return listed();
    };
    if !resolved.reasoning_efforts.is_empty() {
        return Some(resolved.reasoning_efforts.clone());
    }
    if let Some(entry) = catalog.model_efforts.get(&resolved.key()) {
        return entry.clone();
    }
    if resolved.is_default && !catalog.efforts.is_empty() {
        return Some(catalog.efforts.clone());
    }
    if !catalog.models.is_empty() {
        return None;
    }
    listed()
}

fn thinking(store: Store, kind: ProviderKind, model: Option<&ModelInfo>) -> Thinking {
    let offered = levels(store, kind, model);
    let stored = store.agent_default_effort(kind);
    let state = match &offered {
        None => "loading",
        Some(options) if options.is_empty() => "unavailable",
        Some(_) => "ready",
    };
    let selected = match (&offered, &stored) {
        (Some(options), Some(value)) if !options.is_empty() => options
            .iter()
            .any(|option| option.id == *value)
            .then(|| value.clone()),
        _ => stored.clone(),
    }
    .unwrap_or_default();
    let default_label = tr("Default", "默认");
    let summary = match (&offered, &stored) {
        (_, None) => default_label.clone(),
        (Some(options), Some(value)) if !options.is_empty() => options
            .iter()
            .find(|option| option.id == *value)
            .map(|option| level_label(value, &option.label))
            .unwrap_or_else(|| default_label.clone()),
        (_, Some(value)) => level_label(value, ""),
    };
    let mut options = vec![LevelChoice {
        value: String::new(),
        label: default_label,
    }];
    options.extend(
        offered
            .unwrap_or_default()
            .into_iter()
            .map(|option| LevelChoice {
                label: level_label(&option.id, &option.label),
                value: option.id,
            }),
    );
    Thinking {
        state: state.to_owned(),
        options,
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

fn form_levels(
    store: Store,
    kind: ProviderKind,
    model: Option<&ModelInfo>,
) -> (Vec<LevelChoice>, bool) {
    let levels = store
        .agent_model_effort_options(kind, model)
        .into_iter()
        .map(|option| LevelChoice {
            label: level_label(&option.id, &option.label),
            value: option.id,
        })
        .collect();
    (levels, store.agent_model_effort_options_known(kind, model))
}

fn model_row(store: Store, kind: ProviderKind, model: Option<&ModelInfo>) -> ModelRow {
    let (levels, levels_known) = form_levels(store, kind, model);
    ModelRow {
        key: model.map_or_else(String::new, ModelInfo::key),
        name: model.map_or_else(|| tr("Default", "默认"), model_name),
        multiplier: model.and_then(|model| model.credit_multiplier.clone()),
        thinking: thinking(store, kind, model),
        levels,
        levels_known,
    }
}

fn agent_catalog(store: Store, kind: ProviderKind) -> AgentCatalog {
    let catalog = store.agent_model_catalog(kind);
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
        models: catalog
            .models
            .iter()
            .map(|model| model_row(store, kind, Some(model)))
            .collect(),
        fallback: model_row(store, kind, None),
        loaded: catalog.loaded,
        loading: catalog.loading,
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

fn default_choice(store: Store) -> DefaultChoice {
    let has_agent = store
        .agents_signal()
        .with(|list| list.iter().any(|s| store.is_status_selectable(s)));
    let kind = store.effective_default_agent();
    let configured = store.default_model_for(kind);
    let catalog = store.agent_model_catalog(kind);
    let model = configured.as_ref().map_or_else(String::new, |configured| {
        catalog
            .models
            .iter()
            .find(|option| configured.same_model(option))
            .map_or_else(|| configured.key(), ModelInfo::key)
    });
    let label = if has_agent {
        let name = configured.as_ref().map_or_else(
            || tr("Default model", "默认模型"),
            |model| match &model.credit_multiplier {
                Some(multiplier) => format!("{} · {multiplier}", model.name),
                None => model.name.clone(),
            },
        );
        let effort = store
            .agent_default_effort(kind)
            .map_or_else(|| tr("Default", "默认"), |effort| level_label(&effort, ""));
        format!("{} · {name} · {effort}", kind.display_name())
    } else {
        tr("None", "暂无可用")
    };
    DefaultChoice {
        has_agent,
        agent: kind.as_str().to_owned(),
        model,
        label,
    }
}

/// The catalog model with `key`; `None` for the provider default.
pub(super) fn find_model(store: Store, kind: ProviderKind, key: &str) -> Option<ModelInfo> {
    store
        .agent_model_catalog(kind)
        .models
        .into_iter()
        .find(|model| model.key() == key)
}

fn with_kind(kind: &str, command: impl FnOnce(Store, ProviderKind)) {
    if let Some(kind) = ProviderKind::from_name(kind) {
        command(store(), kind);
    }
}

/// Agent and model catalogs, and the new-session default.
#[module]
pub struct Models;

#[module]
impl Models {
    /// Every agent's models.
    pub fn catalogs(_cx: &mut ModuleCx) -> Memo<Catalogs> {
        let store = store();
        computed(move || Catalogs {
            agents: provider::ALL_PROVIDERS
                .iter()
                .map(|&kind| agent_catalog(store, kind))
                .collect(),
        })
    }

    /// The new-session default.
    pub fn default_choice(_cx: &mut ModuleCx) -> Memo<DefaultChoice> {
        let store = store();
        computed(move || default_choice(store))
    }

    /// Loads an agent's models once.
    pub fn ensure(kind: String, _cx: &mut ModuleCx) {
        with_kind(&kind, |store, kind| store.ensure_agent_models_loaded(kind));
    }

    /// Loads the thinking levels of a model; empty is the default row.
    pub fn ensure_thinking(kind: String, model: String, _cx: &mut ModuleCx) {
        with_kind(&kind, |store, kind| {
            let row = find_model(store, kind, &model);
            if let Some(target) = effort_model(store, kind, row.as_ref()) {
                store.ensure_agent_model_efforts_loaded(kind, &target);
            }
        });
    }

    /// Lists an agent's models again.
    pub fn refresh(kind: String, _cx: &mut ModuleCx) {
        with_kind(&kind, |store, kind| store.refresh_agent_models(kind));
    }

    /// Opens the Agents settings tab.
    pub fn manage_agents(_cx: &mut ModuleCx) {
        store().open_settings_at(SettingsTab::Agents);
    }

    /// Sets the default agent of new sessions.
    pub fn set_default_agent(kind: String, _cx: &mut ModuleCx) {
        with_kind(&kind, |store, kind| store.set_default_agent(kind));
    }

    /// Sets the default model of an agent and makes it the default agent.
    pub fn set_default_model(kind: String, model: String, _cx: &mut ModuleCx) {
        with_kind(&kind, |store, kind| {
            if store.effective_default_agent() != kind {
                store.set_default_agent(kind);
            }
            let row = find_model(store, kind, &model);
            store.set_default_model(kind, row);
        });
    }

    /// Picks a model together with its thinking level as the default.
    pub fn set_default_thinking(kind: String, model: String, level: String, _cx: &mut ModuleCx) {
        with_kind(&kind, |store, kind| {
            if store.effective_default_agent() != kind {
                store.set_default_agent(kind);
            }
            let target = find_model(store, kind, &model)
                .and_then(|row| effort_model(store, kind, Some(&row)));
            store.set_default_model(kind, target);
            store.set_agent_launch_effort(kind, level);
        });
    }
}
