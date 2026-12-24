//! Session provider, model and reasoning-effort selection.

use super::super::*;

impl Store {
    /// Switch the provider of a session that has not started yet (the agent is
    /// locked once the first message is sent).
    pub fn set_session_provider(&self, session_id: SessionId, kind: ProviderKind) {
        if !self.is_agent_available(kind) {
            return;
        }
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let meta = model.meta.get_untracked();
        if meta.started || meta.provider == kind {
            return;
        }
        let current_permission_mode = meta.permission_mode;
        let supported_modes = provider::provider(kind).permission_modes();
        let next_permission_mode = if supported_modes.contains(&current_permission_mode) {
            current_permission_mode
        } else {
            let default = provider::provider(kind).default_permission_mode();
            if supported_modes.contains(&default) {
                default
            } else {
                PermissionMode::Ask
            }
        };
        let switched = self.inner.with(|i| {
            let generation = i.next_generation;
            i.next_generation += 1;
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return false;
            };
            rt.provider = provider::provider(kind);
            // Dropping the old handle closes its stdin so the old process exits;
            // bumping the generation makes its remaining events stale.
            rt.process = None;
            rt.reducer = Reducer::new();
            rt.allowed_tools.clear();
            rt.pending_model = None;
            rt.pending_texts.clear();
            rt.current_turn_id = None;
            rt.session_ready = false;
            rt.spawned_effort = None;
            rt.spawned_permission_mode = None;
            super::permission::reset_permission_runtime(rt);
            rt.catalog_source = CatalogSource::None;
            rt.awaiting_default_model = true;
            rt.generation = generation;
            true
        });
        if !switched {
            return;
        }
        model.meta.update(|m| {
            m.provider = kind;
            m.model = None;
            m.permission_mode = next_permission_mode;
            m.context_tokens = None;
            m.context_window = None;
            m.context_ratio = None;
            // An idle process started for the model catalog may already have
            // reported a session id of the previous provider; drop it.
            m.session_id = None;
        });
        model.models.set(Vec::new());
        model.models_loaded.set(false);
        model
            .permission_modes
            .set(provider::provider(kind).permission_modes().to_vec());
        let mut effort_state = provider::provider(kind).default_effort_state();
        if let Some(effort) = self.agent_default_effort(kind) {
            let supported = effort_state.options.is_empty()
                || effort_state
                    .options
                    .iter()
                    .any(|option| option.id == effort);
            if supported {
                effort_state.selected = Some(effort);
            }
        }
        model.effort.set(effort_state);
        model.permission.set(None);
        self.seed_session_from_catalog(model, kind);
        self.ensure_agent_models_loaded(kind);
        self.save_state();
    }

    /// Make sure the session's provider model catalog has been requested.
    /// Seeds from the shared catalog immediately and refreshes it in the
    /// background when stale; never spawns the session's own process.
    pub fn ensure_models_loaded(&self, session_id: SessionId) {
        self.prefetch_session_catalog(session_id);
    }

    /// Select a reasoning/thinking effort level for the session. `None` means
    /// the provider/model default (when the provider offers that choice).
    pub fn set_session_effort(&self, session_id: SessionId, effort: Option<String>) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let state = model.effort.get_untracked();
        match &effort {
            Some(id) if !state.supports(id) => return,
            None if !state.allow_default => return,
            _ => {}
        }
        if state.selected == effort {
            return;
        }
        let config_id = state.config_id.clone();
        model.effort.update(|state| state.selected = effort.clone());
        if let Some(effort) = effort.as_deref() {
            let send = self.inner.with(|i| {
                let rt = i.runtime.get(&session_id)?;
                let process = rt.process.clone()?;
                if rt.provider.defers_effort_until_session() && !rt.session_ready {
                    return None;
                }
                let stored_id = rt
                    .model
                    .meta
                    .get_untracked()
                    .session_id
                    .or_else(|| rt.reducer.session_id().map(str::to_owned));
                let line = rt.provider.set_reasoning_effort_line(
                    stored_id.as_deref(),
                    config_id.as_deref(),
                    effort,
                )?;
                Some((process, line))
            });
            if let Some((process, line)) = send {
                process.send_line(line);
            }
        }
        self.save_state();
    }

    /// Select a model for the session (allowed at any time, including mid-turn).
    pub fn set_session_model(&self, session_id: SessionId, chosen: ModelInfo) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return;
            };
            let stored_id = rt
                .reducer
                .session_id()
                .map(str::to_owned)
                .or_else(|| rt.model.meta.get_untracked().session_id);
            rt.awaiting_default_model = false;
            if let Some(process) = rt.process.clone() {
                if let Some(line) = rt.provider.set_model_line(stored_id.as_deref(), &chosen) {
                    process.send_line(line);
                    if let Some(efforts_line) = rt.provider.efforts_request_line() {
                        process.send_line(efforts_line);
                    }
                    rt.pending_model = None;
                } else if rt.provider.defers_model_until_session() {
                    rt.pending_model = Some(chosen.clone());
                } else {
                    rt.pending_model = None;
                }
            } else {
                rt.pending_model = Some(chosen.clone());
            }
        });
        let chosen_window = chosen.context_window;
        let provider_kind = model.meta.get_untracked().provider;
        model.meta.update(|m| {
            m.model = Some(chosen);
            if let Some(window) = chosen_window {
                m.context_window = Some(window);
            }
        });
        if provider::provider(provider_kind).effort_tracks_model_config() {
            model.effort.update(|state| {
                state.options.clear();
                state.config_id = None;
            });
        }
        self.sync_effort_state(model);
        if provider::provider(provider_kind).effort_tracks_model_config() {
            // ACP-style effort menus depend on the active model's config, so
            // start the session process to learn them after a model change.
            self.ensure_process(session_id);
        }
        self.save_state();
    }

    /// Effort passed to a provider for the next turn. Codex reverts to the
    /// model's default explicitly when the user picks Default, because its
    /// thread keeps earlier per-turn overrides.
    pub(super) fn effective_effort(&self, session: SessionModel) -> Option<String> {
        let state = session.effort.get_untracked();
        if let Some(selected) = state.selected {
            return Some(selected);
        }
        if session.meta.get_untracked().provider != ProviderKind::Codex {
            return None;
        }
        let meta = session.meta.get_untracked();
        let current = meta.model.as_ref()?;
        session.models.with_untracked(|models| {
            models
                .iter()
                .find(|model| {
                    model.id == current.id || model.key() == current.key()
                })
                .and_then(|model| model.default_effort.clone())
        })
    }

    /// Keep Codex's effort choices in sync with the active model catalog.
    pub(in crate::state) fn sync_effort_state(&self, model: SessionModel) {
        if model.meta.get_untracked().provider != ProviderKind::Codex {
            return;
        }
        let meta = model.meta.get_untracked();
        let Some(current) = meta.model.as_ref() else {
            return;
        };
        let found = model.models.with_untracked(|models| {
            models
                .iter()
                .find(|model| model.id == current.id || model.key() == current.key())
                .cloned()
        });
        let Some(found) = found else {
            return;
        };
        if found.reasoning_efforts.is_empty() {
            model.effort.set(EffortState::default());
            return;
        }
        let options = found.reasoning_efforts;
        let selected = model.effort.with_untracked(|state| {
            state
                .selected
                .clone()
                .filter(|id| options.iter().any(|option| option.id == *id))
        });
        model.effort.set(EffortState {
            options,
            selected,
            allow_default: true,
            config_id: None,
        });
    }
}
