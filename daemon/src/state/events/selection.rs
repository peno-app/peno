//! Session selection events: model catalog, slash commands, efforts and
//! pending settings applied on session start.

use super::super::settings::LiveEfforts;
use super::super::*;

impl Store {
    /// Resolve the session's current model against its listed catalog, filling in
    /// the precise descriptor or context window when known. Returns whether
    /// persisted metadata changed.
    pub(in crate::state) fn resolve_session_model(&self, model: &SessionModel) -> bool {
        let current = model.meta.get_untracked().model;
        let Some(current) = current else {
            return false;
        };
        let resolved = model.models.with_untracked(|catalog| {
            catalog
                .iter()
                .find(|option| current.same_model(option))
                .cloned()
        });
        let Some(resolved) = resolved else {
            return false;
        };
        let resolved_window = resolved.context_window;
        let mut changed = false;
        if resolved != current {
            model.meta.update(|m| m.model = Some(resolved));
            changed = true;
        }
        if let Some(window) = resolved_window {
            let fill = model.meta.get_untracked().context_window.is_none();
            if fill {
                model.meta.update(|m| m.context_window = Some(window));
                changed = true;
            }
        }
        changed
    }

    /// Handle the provider listing its model catalog.
    pub(super) fn handle_models_listed(
        &self,
        session_id: SessionId,
        model: SessionModel,
        session_kind: Option<ProviderKind>,
        models: Vec<ModelInfo>,
    ) -> bool {
        let mut persisted = false;
        model.models.set(models.clone());
        model.models_loaded.set(true);
        self.inner.with(|i| {
            if let Some(rt) = i.runtime.get_mut(&session_id) {
                rt.catalog_source = CatalogSource::Live;
                rt.awaiting_default_model = false;
            }
        });
        if self.resolve_session_model(&model) {
            persisted = true;
        }
        self.sync_effort_state(model);
        if let Some(kind) = session_kind {
            self.record_live_models(kind, models);
        }
        persisted
    }

    /// Handle the provider listing its reasoning-effort choices.
    pub(super) fn handle_efforts_listed(
        &self,
        session_id: SessionId,
        model: SessionModel,
        session_kind: Option<ProviderKind>,
        listed: LiveEfforts,
    ) -> bool {
        let live = (!listed.options.is_empty()).then(|| listed.clone());
        let LiveEfforts {
            options,
            config_id,
            selected: server_selected,
            allow_default,
        } = listed;
        let mut persisted = false;
        let existing = model.effort.with_untracked(|state| state.selected.clone());
        let selected = if options.is_empty() {
            None
        } else {
            match &existing {
                Some(current) if options.iter().any(|option| option.id == *current) => {
                    Some(current.clone())
                }
                _ => server_selected.clone(),
            }
        };
        if existing != selected {
            persisted = true;
        }
        if let Some(key) = session_effort_key(model) {
            let previous = model
                .effort_by_model
                .with_untracked(|efforts| efforts.get(&key).cloned());
            if previous != Some(selected.clone()) {
                model.effort_by_model.update(|efforts| {
                    efforts.insert(key, selected.clone());
                });
                persisted = true;
            }
        }
        let should_apply = !options.is_empty()
            && selected
                .as_deref()
                .is_some_and(|id| options.iter().any(|option| option.id == id))
            && selected != server_selected;
        if let Some(kind) = session_kind
            && provider::provider(kind).effort_tracks_model_config()
            && let Some(current) = model.meta.with_untracked(|meta| meta.model.clone())
        {
            self.record_live_model_efforts(kind, current.key(), options.clone());
        }
        model.effort.set(EffortState {
            options,
            selected: selected.clone(),
            allow_default,
            config_id,
        });
        if should_apply && let Some(effort) = selected {
            let send = self.inner.with(|i| {
                let rt = i.runtime.get(&session_id)?;
                let process = rt.process.clone()?;
                if !rt.provider.defers_effort_until_session() || !rt.session_ready {
                    return None;
                }
                let state = rt.model.effort.get_untracked();
                if !state.supports(&effort) {
                    return None;
                }
                let stored_id = rt
                    .model
                    .meta
                    .get_untracked()
                    .session_id
                    .or_else(|| rt.reducer.session_id().map(str::to_owned))?;
                let line = rt.provider.set_reasoning_effort_line(
                    Some(&stored_id),
                    state.config_id.as_deref(),
                    &effort,
                )?;
                Some((process, line))
            });
            if let Some((process, line)) = send {
                process.send_line(line);
            }
        }
        if let (Some(kind), Some(efforts)) = (session_kind, live) {
            self.record_live_efforts(kind, efforts);
        }
        persisted
    }

    /// Handle the provider reporting the selected reasoning effort changed.
    pub(super) fn handle_effort_changed(
        &self,
        model: SessionModel,
        selected: Option<String>,
    ) -> bool {
        let previous = model.effort.with_untracked(|state| state.selected.clone());
        let mut persisted = previous != selected;
        model
            .effort
            .update(|state| state.selected = selected.clone());
        if let Some(key) = session_effort_key(model) {
            let changed = model
                .effort_by_model
                .with_untracked(|efforts| efforts.get(&key).cloned() != Some(selected.clone()));
            if changed {
                model.effort_by_model.update(|efforts| {
                    efforts.insert(key, selected);
                });
                persisted = true;
            }
        }
        persisted
    }

    /// A provider may learn its session id from any event (e.g. Pi's
    /// get_state response); mirror it into the metadata when it changes.
    pub(super) fn sync_learned_session_id(
        &self,
        session_id: SessionId,
        model: SessionModel,
    ) -> bool {
        let learned_session_id = self.inner.with(|i| {
            let rt = i.runtime.get(&session_id)?;
            let id = rt.reducer.session_id()?.to_owned();
            let current = rt.model.meta.get_untracked().session_id;
            (current.as_deref() != Some(id.as_str())).then_some(id)
        });
        if let Some(id) = learned_session_id {
            model.meta.update(|m| m.session_id = Some(id));
            true
        } else {
            false
        }
    }

    /// Drop the answered switch; when rejected, restore the selection the
    /// provider is still running and say so. Returns whether metadata changed.
    pub(super) fn handle_model_switch_settled(
        &self,
        session_id: SessionId,
        model: SessionModel,
        error: Option<String>,
    ) -> bool {
        let rejected = self.inner.with(|i| {
            let rt = i.runtime.get_mut(&session_id)?;
            let switch = rt.model_switches.pop_front()?;
            error.as_ref()?;
            // A later switch started from the rejected model must fall back
            // past it.
            if let Some(next) = rt.model_switches.front_mut() {
                next.previous = switch.previous;
                return Some((switch.requested, None));
            }
            Some((switch.requested, Some(switch.previous)))
        });
        let Some((requested, restore)) = rejected else {
            return false;
        };
        let name = &requested.name;
        let error = error.unwrap_or_default();
        self.push_notice(
            session_id,
            model,
            if crate::i18n::chinese() {
                format!("切换到模型 {name} 失败：{error}")
            } else {
                format!("Failed to switch to model {name}: {error}")
            },
            NoticeTone::Error,
        );
        let Some(previous) = restore else {
            return false;
        };
        model.meta.update(|m| {
            // If a message already went out under a divider naming the rejected
            // model, the next one shows the way back.
            if m.started {
                m.model_log.switching_from(requested.clone());
            }
            m.model = previous.model;
            m.context_window = previous.context_window;
        });
        model
            .effort
            .update(|state| state.selected = previous.effort);
        true
    }

    /// Whether a live model switch is still waiting for the provider's answer.
    pub(super) fn model_switch_pending(&self, session_id: SessionId) -> bool {
        self.inner.with(|i| {
            i.runtime.get(&session_id).is_some_and(|rt| {
                rt.provider.reports_model_switch() && !rt.model_switches.is_empty()
            })
        })
    }

    /// Apply pending model/effort selections after the session handshake and
    /// finish permission setup. Returns whether metadata changed.
    pub(super) fn handle_session_started(
        &self,
        session_id: SessionId,
        model: SessionModel,
    ) -> bool {
        let apply_pending = self.inner.with(|i| {
            let rt = i.runtime.get_mut(&session_id)?;
            rt.session_ready = true;
            let id = rt
                .model
                .meta
                .get_untracked()
                .session_id
                .or_else(|| rt.reducer.session_id().map(str::to_owned));
            let mut pending_switch = None;
            let model_line = match (rt.pending_model.take(), id.as_deref()) {
                (Some(pending), Some(id)) => {
                    let line = rt.provider.set_model_line(Some(id), &pending);
                    if line.is_some() && rt.provider.reports_model_switch() {
                        let meta = rt.model.meta.get_untracked();
                        let previous_model = rt
                            .reducer
                            .model()
                            .map(|id| {
                                let observed = ModelInfo::from_observed(id.to_owned());
                                let catalog = rt.model.models.with_untracked(|models| {
                                    models
                                        .iter()
                                        .find(|option| observed.same_model(option))
                                        .cloned()
                                });
                                catalog.unwrap_or(observed)
                            })
                            .or(meta.model);
                        let previous_window = previous_model
                            .as_ref()
                            .and_then(|model| model.context_window)
                            .or(meta.context_window);
                        pending_switch = Some(ModelSwitch {
                            requested: pending,
                            previous: ModelSelection {
                                model: previous_model,
                                context_window: previous_window,
                                effort: rt.model.effort.get_untracked().selected,
                            },
                        });
                    }
                    line
                }
                (Some(pending), None) => {
                    rt.pending_model = Some(pending);
                    None
                }
                _ => None,
            };
            if let Some(switch) = pending_switch {
                rt.model_switches.push_back(switch);
            }
            let effort_line = if rt.provider.defers_effort_until_session()
                && (model_line.is_none() || !rt.provider.effort_tracks_model_config())
            {
                let state = rt.model.effort.get_untracked();
                match (state.selected.clone(), id.as_deref()) {
                    (Some(effort), Some(id)) if state.supports(&effort) => rt
                        .provider
                        .set_reasoning_effort_line(Some(id), state.config_id.as_deref(), &effort),
                    _ => None,
                }
            } else {
                None
            };
            Some((rt.process.clone(), model_line, effort_line))
        });
        if let Some((process, model_line, effort_line)) = apply_pending
            && let Some(process) = process
        {
            if let Some(line) = model_line {
                process.send_line(line);
            }
            if let Some(line) = effort_line {
                process.send_line(line);
            }
        }
        let persisted = self.finish_session_start_permission(session_id, model);
        let permission_pending = self.send_permission_mode_if_needed(session_id);
        if !permission_pending {
            self.flush_pending_texts(session_id, model);
        }
        persisted
    }

    /// Likewise for the model the provider reports as current: only fill it
    /// in while the user has not picked one.
    pub(super) fn observe_current_model(&self, session_id: SessionId, model: SessionModel) -> bool {
        let observed_model = self.inner.with(|i| {
            i.runtime
                .get(&session_id)
                .and_then(|rt| rt.reducer.model().map(str::to_owned))
        });
        if let Some(observed) = observed_model {
            let mut persisted = false;
            if model.meta.get_untracked().model.is_none() {
                let observed_info = ModelInfo::from_observed(observed);
                let resolved = model.models.with_untracked(|catalog| {
                    catalog
                        .iter()
                        .find(|option| observed_info.same_model(option))
                        .cloned()
                });
                model.meta.update(|m| {
                    m.model = Some(resolved.unwrap_or(observed_info));
                });
                persisted = true;
            }
            self.sync_effort_state(model);
            persisted
        } else {
            false
        }
    }
}

fn session_effort_key(model: SessionModel) -> Option<String> {
    model.meta.with_untracked(|meta| {
        meta.model
            .as_ref()
            .map(|current| effort_map_key(meta.provider, current))
    })
}
