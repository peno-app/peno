//! Session provider, model and reasoning-effort selection.

use super::super::*;

impl Store {
    /// Switch the provider of a session that has not started yet (the agent is
    /// locked once the first message is sent).
    pub fn set_session_provider(&self, session_id: SessionId, kind: ProviderKind) {
        self.switch_session_provider(session_id, kind, true);
    }

    /// Switch provider without recording it as the user's remembered choice
    /// (used when a disabled agent forces unstarted sessions onto a fallback).
    pub(in crate::state) fn switch_session_provider(
        &self,
        session_id: SessionId,
        kind: ProviderKind,
        record: bool,
    ) {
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
        let next_permission_mode = self.default_permission_mode_for(kind);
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
            rt.model_switches.clear();
            rt.pending_texts.clear();
            rt.current_turn_id = None;
            rt.pending_steer = None;
            rt.steer_disabled = false;
            rt.steer_interrupt_pending = false;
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
        self.capture_current_model_effort(model);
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
        if record {
            self.record_session_selection(session_id);
        }
        self.save_state();
    }

    /// Make sure the session's provider model catalog has been requested.
    /// Seeds from the shared catalog immediately and refreshes it in the
    /// background when stale; never spawns the session's own process.
    pub fn ensure_models_loaded(&self, session_id: SessionId) {
        self.prefetch_session_catalog(session_id);
    }

    /// Record the current model's active effort in the session's per-model map.
    fn capture_current_model_effort(&self, model: SessionModel) {
        let meta = model.meta.get_untracked();
        let Some(current) = meta.model else {
            return;
        };
        let state = model.effort.get_untracked();
        if state.selected.is_none() && state.options.is_empty() {
            return;
        }
        let key = effort_map_key(meta.provider, &current);
        model.effort_by_model.update(|efforts| {
            efforts.insert(key, state.selected);
        });
    }

    /// Record `selected` as the current model's effective effort.
    fn record_current_model_effort(&self, model: SessionModel, selected: Option<String>) -> bool {
        let meta = model.meta.get_untracked();
        let Some(current) = meta.model else {
            return false;
        };
        let key = effort_map_key(meta.provider, &current);
        model.effort_by_model.update(|efforts| {
            efforts.insert(key, selected);
        });
        true
    }

    /// Effort a model receives when the session has no remembered choice for
    /// it: the agent's configured default, then the provider-reported default.
    fn default_effort_for_model(
        &self,
        model: SessionModel,
        kind: ProviderKind,
        chosen: &ModelInfo,
    ) -> Option<String> {
        let key = effort_map_key(kind, chosen);
        match model
            .effort_by_model
            .with_untracked(|efforts| efforts.get(&key).cloned())
        {
            Some(effort) => effort,
            None => self.agent_default_effort(kind).or_else(|| {
                if provider::provider(kind).effort_tracks_model_config() {
                    self.agent_model_catalog(kind).effort_selected
                } else if kind == ProviderKind::Codex {
                    None
                } else {
                    model.effort.get_untracked().selected
                }
            }),
        }
    }

    /// Apply `desired` to the session effort state for `chosen`. Returns the
    /// effective selection when the model's choices are known now; `None` when
    /// the provider must report the new model's choices first.
    fn apply_model_effort(
        &self,
        model: SessionModel,
        kind: ProviderKind,
        chosen: &ModelInfo,
        desired: Option<String>,
    ) -> Option<Option<String>> {
        if kind == ProviderKind::Codex {
            let mut options = chosen.reasoning_efforts.clone();
            if options.is_empty() {
                options = model.models.with_untracked(|models| {
                    models
                        .iter()
                        .find(|option| chosen.same_model(option))
                        .map(|option| option.reasoning_efforts.clone())
                        .unwrap_or_default()
                });
            }
            if options.is_empty() {
                model.effort.set(EffortState::default());
                return None;
            }
            let selected = desired.filter(|id| options.iter().any(|option| option.id == *id));
            model.effort.set(EffortState {
                options,
                selected: selected.clone(),
                allow_default: true,
                config_id: None,
            });
            return Some(selected);
        }
        if provider::provider(kind).effort_tracks_model_config() {
            model.effort.update(|state| {
                state.options.clear();
                state.config_id = None;
                state.allow_default = false;
                state.selected = desired;
            });
            return None;
        }
        let current = model.effort.get_untracked();
        if current.options.is_empty() {
            model.effort.update(|state| state.selected = desired);
            return None;
        }
        let selected = desired.filter(|id| current.options.iter().any(|option| option.id == *id));
        model
            .effort
            .update(|state| state.selected = selected.clone());
        Some(selected)
    }

    /// Select a model, optionally with an explicit effort choice from the
    /// picker. Without an explicit choice the target model's remembered effort
    /// (or its default fallback) is restored.
    fn change_session_model(
        &self,
        session_id: SessionId,
        model: SessionModel,
        chosen: ModelInfo,
        explicit_effort: Option<Option<String>>,
    ) {
        let kind = model.meta.get_untracked().provider;
        let target_key = effort_map_key(kind, &chosen);
        let meta = model.meta.get_untracked();
        let previous = ModelSelection {
            model: meta.model,
            context_window: meta.context_window,
            effort: model.effort.with_untracked(|state| state.selected.clone()),
        };
        self.capture_current_model_effort(model);
        let explicit = explicit_effort.is_some();
        let desired = match explicit_effort {
            Some(effort) => effort,
            None => self.default_effort_for_model(model, kind, &chosen),
        };
        let known_selected = self.apply_model_effort(model, kind, &chosen, desired.clone());
        if let Some(selected) = known_selected {
            model.effort_by_model.update(|efforts| {
                efforts.insert(target_key.clone(), selected);
            });
        } else if explicit {
            model.effort_by_model.update(|efforts| {
                efforts.insert(target_key.clone(), desired.clone());
            });
        }
        let chosen_window = chosen.context_window;
        model.meta.update(|m| {
            if m.started
                && let Some(from) = m.model.clone()
            {
                m.model_log.switching_from(from);
            }
            m.model = Some(chosen.clone());
            if let Some(window) = chosen_window {
                m.context_window = Some(window);
            }
        });
        let tracking = provider::provider(kind).effort_tracks_model_config();
        let out = self.inner.with(
            |i| -> Option<(crate::agent::runtime::ChildHandle, Vec<String>)> {
                let rt = i.runtime.get_mut(&session_id)?;
                let stored_id = rt
                    .reducer
                    .session_id()
                    .map(str::to_owned)
                    .or_else(|| rt.model.meta.get_untracked().session_id);
                rt.awaiting_default_model = false;
                let Some(process) = rt.process.clone() else {
                    rt.pending_model = Some(chosen.clone());
                    return None;
                };
                let mut lines = Vec::new();
                if let Some(line) = rt.provider.set_model_line(stored_id.as_deref(), &chosen) {
                    lines.push(line);
                    if rt.provider.reports_model_switch() {
                        rt.model_switches.push_back(ModelSwitch {
                            requested: chosen.clone(),
                            previous,
                        });
                    }
                    if let Some(efforts_line) = rt.provider.efforts_request_line() {
                        lines.push(efforts_line);
                    }
                    rt.pending_model = None;
                    if !tracking {
                        let state = model.effort.get_untracked();
                        if let Some(effort) = state.selected {
                            let ready =
                                !rt.provider.defers_effort_until_session() || rt.session_ready;
                            if ready
                                && let Some(line) = rt.provider.set_reasoning_effort_line(
                                    stored_id.as_deref(),
                                    state.config_id.as_deref(),
                                    &effort,
                                )
                            {
                                lines.push(line);
                            }
                        }
                    }
                } else if rt.provider.defers_model_until_session() {
                    rt.pending_model = Some(chosen.clone());
                } else {
                    rt.pending_model = None;
                }
                Some((process, lines))
            },
        );
        if let Some((process, lines)) = out {
            for line in lines {
                process.send_line(line);
            }
        }
        if tracking {
            // ACP-style effort menus depend on the active model's config: use the
            // catalog's learned choices right away, probe them when unknown, and
            // start/refresh the session process to report live choices.
            self.sync_tracked_effort_from_catalog(model);
            if model
                .effort
                .with_untracked(|state| state.options.is_empty())
            {
                self.ensure_agent_model_efforts_loaded(kind, &chosen);
            }
            self.ensure_process(session_id);
        }
        self.record_session_selection(session_id);
        self.save_state();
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
        let changed = state.selected != effort;
        let config_id = state.config_id.clone();
        if changed {
            model.effort.update(|state| state.selected = effort.clone());
        }
        let recorded = self.record_current_model_effort(model, effort.clone());
        if changed && let Some(effort) = effort.as_deref() {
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
        if changed || recorded {
            self.record_session_selection(session_id);
            self.save_state();
        }
    }

    /// Select a model together with an explicit effort choice from its hover
    /// menu. Both are applied in one daemon-side step so ACP model switches can
    /// wait for the target model's choices before sending the effort write.
    pub fn set_session_model_effort(
        &self,
        session_id: SessionId,
        chosen: ModelInfo,
        effort: Option<String>,
    ) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let same = model.meta.with_untracked(|meta| {
            meta.model
                .as_ref()
                .is_some_and(|current| current.same_model(&chosen))
        });
        if same {
            self.set_session_effort(session_id, effort);
            return;
        }
        self.change_session_model(session_id, model, chosen, Some(effort));
    }

    /// Select a model for the session (allowed at any time, including mid-turn).
    pub fn set_session_model(&self, session_id: SessionId, chosen: ModelInfo) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let same = model.meta.with_untracked(|meta| {
            meta.model
                .as_ref()
                .is_some_and(|current| current.same_model(&chosen))
        });
        if same {
            let changed = model
                .meta
                .with_untracked(|meta| meta.model.as_ref() != Some(&chosen));
            if changed {
                let chosen_window = chosen.context_window;
                model.meta.update(|m| {
                    m.model = Some(chosen);
                    if let Some(window) = chosen_window {
                        m.context_window = Some(window);
                    }
                });
                self.save_state();
            }
            return;
        }
        self.change_session_model(session_id, model, chosen, None);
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
                .find(|model| model.id == current.id || model.key() == current.key())
                .and_then(|model| model.default_effort.clone())
        })
    }

    /// ACP providers whose effort choices depend on the active model (Qoder,
    /// CodeBuddy, ...) can reuse choices learned by the shared model catalog
    /// before the live session reports them (or when the phone never opened the
    /// desktop picker that normally triggers the probe).
    pub(in crate::state) fn sync_tracked_effort_from_catalog(&self, model: SessionModel) {
        let meta = model.meta.get_untracked();
        let kind = meta.provider;
        if !provider::provider(kind).effort_tracks_model_config() {
            return;
        }
        let Some(current) = meta.model.as_ref() else {
            return;
        };
        let catalog = self.agent_model_catalog(kind);
        let options = self.agent_model_effort_options(kind, Some(current));
        if options.is_empty() {
            return;
        }
        let existing = model.effort.get_untracked();
        if !existing.options.is_empty() {
            // Live options from the running session take precedence over cached ones.
            return;
        }
        let desired = existing.selected.clone().or_else(|| {
            catalog
                .effort_selected
                .clone()
                .filter(|id| options.iter().any(|option| option.id == *id))
        });
        let selected = desired.filter(|id| options.iter().any(|option| option.id == *id));
        model.effort.set(EffortState {
            options,
            selected,
            allow_default: catalog.effort_allow_default,
            config_id: existing.config_id,
        });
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
        let found = model
            .models
            .with_untracked(|models| {
                models
                    .iter()
                    .find(|model| model.id == current.id || model.key() == current.key())
                    .cloned()
            })
            .unwrap_or_else(|| current.clone());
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
