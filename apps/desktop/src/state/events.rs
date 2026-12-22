//! Runtime events: child-process events, agent event reduction, notifications and turn metrics.

use super::helpers::now_unix_millis;
use super::settings::LiveEfforts;
use super::*;

impl Store {
    /// Resolve the session's current model against its listed catalog, filling in
    /// the precise descriptor or context window when known. Returns whether
    /// persisted metadata changed.
    pub(super) fn resolve_session_model(&self, model: &SessionModel) -> bool {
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

    /// Handle a child process event. Returns `false` when the event comes from a stale
    /// process and the event loop should exit.
    pub(super) fn handle_runtime_event(
        &self,
        session_id: SessionId,
        generation: u64,
        event: RuntimeEvent,
    ) -> bool {
        let Some(model) = self.session_model(session_id) else {
            return false;
        };
        match event {
            RuntimeEvent::Agent(event) => {
                self.handle_agent_event(session_id, generation, model, event)
            }
            RuntimeEvent::Stderr(line) => {
                log::debug!("[claude stderr {session_id}] {line}");
                true
            }
            RuntimeEvent::SpawnFailed(message) => {
                let current = self
                    .inner
                    .with(|i| i.runtime.get(&session_id).map(|rt| rt.generation));
                if current != Some(generation) {
                    return false;
                }
                self.inner.with(|i| {
                    if let Some(rt) = i.runtime.get_mut(&session_id) {
                        rt.process = None;
                        rt.spawned_effort = None;
                        rt.permission_config_id = None;
                        rt.agent_permission_modes.clear();
                        rt.permission_capability_known = false;
                        rt.reported_permission_mode = None;
                        rt.pending_permission_request = None;
                        rt.pending_permission_report = None;
                        rt.permission_retry_on_idle = false;
                    }
                });
                model.models_loaded.set(true);
                let name = model.meta.get_untracked().provider.display_name();
                self.push_notice(
                    session_id,
                    model,
                    if crate::i18n::chinese() {
                        format!("启动 {name} 失败：{message}")
                    } else {
                        format!("Failed to start {name}: {message}")
                    },
                    NoticeTone::Error,
                );
                model.meta.update(|m| m.status = SessionStatus::Idle);
                self.clear_live_speed(session_id, model);
                true
            }
            RuntimeEvent::Exited(code) => {
                let current = self
                    .inner
                    .with(|i| i.runtime.get(&session_id).map(|rt| rt.generation));
                if current != Some(generation) {
                    return false;
                }
                let was_busy = model.meta.get_untracked().status != SessionStatus::Idle;
                self.inner.with(|i| {
                    if let Some(rt) = i.runtime.get_mut(&session_id) {
                        rt.process = None;
                        rt.spawned_effort = None;
                        rt.spawned_permission_mode = None;
                        rt.permission_config_id = None;
                        rt.agent_permission_modes.clear();
                        rt.permission_capability_known = false;
                        rt.reported_permission_mode = None;
                        rt.pending_permission_request = None;
                        rt.pending_permission_report = None;
                        rt.permission_retry_on_idle = false;
                    }
                });
                model.models_loaded.set(true);
                model.permission.set(None);
                if was_busy {
                    let name = model.meta.get_untracked().provider.display_name();
                    let text = if crate::i18n::chinese() {
                        match code {
                            Some(code) => format!("{name} 进程已退出（代码 {code}）"),
                            None => format!("{name} 进程已退出"),
                        }
                    } else {
                        match code {
                            Some(code) => format!("{name} process exited (code {code})"),
                            None => format!("{name} process exited"),
                        }
                    };
                    self.push_notice(session_id, model, text, NoticeTone::Warning);
                }
                model.meta.update(|m| m.status = SessionStatus::Idle);
                self.clear_live_speed(session_id, model);
                true
            }
        }
    }

    fn handle_agent_event(
        &self,
        session_id: SessionId,
        generation: u64,
        model: SessionModel,
        event: AgentEvent,
    ) -> bool {
        let current = self
            .inner
            .with(|i| i.runtime.get(&session_id).map(|rt| rt.generation));
        if current != Some(generation) {
            return false;
        }
        // ACP providers open/load their session only after `initialize`
        // has completed; sending `session/new` too early is rejected.
        if matches!(&event, AgentEvent::ProviderReady) {
            let (process, line) = self.inner.with(|i| {
                let Some(rt) = i.runtime.get_mut(&session_id) else {
                    return (None, None);
                };
                let resume = rt
                    .model
                    .meta
                    .get_untracked()
                    .session_id
                    .or_else(|| rt.reducer.session_id().map(str::to_owned));
                let line = rt.provider.session_open_line(&rt.cwd, resume.as_deref());
                (rt.process.clone(), line)
            });
            if let (Some(process), Some(line)) = (process, line) {
                process.send_line(line);
            }
            return true;
        }
        // Permission request: may be auto-allowed.
        let permission_request = match &event {
            AgentEvent::PermissionRequest {
                request_id,
                raw_id,
                tool_name,
                input,
                description,
                tool_use_id,
                options,
            } => Some((
                request_id.clone(),
                raw_id.clone(),
                tool_name.clone(),
                input.clone(),
                description.clone(),
                tool_use_id.clone(),
                options.clone(),
            )),
            _ => None,
        };
        if let Some((request_id, raw_id, tool_name, input, description, tool_use_id, options)) =
            permission_request
        {
            let permission_mode = model.meta.get_untracked().permission_mode;
            let (full_access_confirmed, tool_allowed) = self
                .inner
                .with(|i| {
                    let Some(rt) = i.runtime.get(&session_id) else {
                        return (false, false);
                    };
                    let tool_allowed = rt.allowed_tools.contains(&tool_name);
                    let confirmed = if rt.provider.defers_permission_mode_until_session() {
                        if rt
                            .agent_permission_modes
                            .contains(&PermissionMode::FullAccess)
                        {
                            rt.reported_permission_mode == Some(PermissionMode::FullAccess)
                        } else {
                            // Older agents without native Full access are
                            // enforced by the app answering permission requests.
                            true
                        }
                    } else {
                        true
                    };
                    (confirmed, tool_allowed)
                });
            let full_access = permission_mode == PermissionMode::FullAccess
                && full_access_confirmed;
            let auto_allow = full_access || tool_allowed;
            if auto_allow {
                let always = full_access;
                self.inner.with(|i| {
                    if let Some(rt) = i.runtime.get(&session_id) {
                        if let Some(process) = &rt.process {
                            if let Some(line) = rt.provider.permission_line(
                                &request_id,
                                raw_id.as_ref(),
                                &input,
                                &options,
                                true,
                                always,
                                "",
                            ) {
                                process.send_line(line);
                            }
                        }
                    }
                });
                return true;
            }
            let summary = permission_summary(&tool_name, &input, description.as_deref());
            let pending = PendingPermission {
                request_id: request_id.clone(),
                raw_id: raw_id.clone(),
                tool_name: tool_name.clone(),
                summary: summary.clone(),
                input: input.clone(),
                tool_use_id: tool_use_id.clone(),
                options: options.clone(),
            };
            let changes = self.apply_to_reducer(
                session_id,
                AgentEvent::PermissionRequest {
                    request_id,
                    raw_id,
                    tool_name: tool_name.clone(),
                    input,
                    description,
                    tool_use_id,
                    options,
                },
            );
            self.apply_changes(model, changes);
            model.permission.set(Some(pending));
            model
                .meta
                .update(|m| m.status = SessionStatus::WaitingPermission);
            model.attention.set(true);
            self.maybe_notify(
                session_id,
                &format!("agent-need-{session_id}"),
                &tr("Approval required", "需要审批"),
                &format!("{tool_name} · {summary}"),
            );
            return true;
        }
        match &event {
            AgentEvent::TextDelta { text, .. } | AgentEvent::ThinkingDelta { text, .. } => {
                let chars = text.chars().count() as u64;
                self.record_stream_chunk(session_id, model, chars, true);
            }
            AgentEvent::TextComplete { text, .. } | AgentEvent::ThinkingComplete { text, .. } => {
                let chars = text.chars().count() as u64;
                self.record_stream_chunk(session_id, model, chars, false);
            }
            _ => {}
        }
        let turn = match &event {
            AgentEvent::TurnFinished(finished) => Some(finished.clone()),
            _ => None,
        };
        let finished_metrics = match &event {
            AgentEvent::TurnFinished(finished) => self.take_finished_metrics(session_id, finished),
            _ => None,
        };
        let started_turn = match &event {
            AgentEvent::TurnStarted { turn_id } => Some(turn_id.clone()),
            _ => None,
        };
        let session_started = matches!(
            &event,
            AgentEvent::SessionStarted {
                session_id: Some(_),
                ..
            }
        );
        let session_kind = self
            .inner
            .with(|i| i.runtime.get(&session_id).map(|rt| rt.provider.kind()));
        let listed_models = match &event {
            AgentEvent::ModelsListed { models } => Some(models.clone()),
            _ => None,
        };
        let listed_commands = match &event {
            AgentEvent::SlashCommandsListed { commands } => Some(commands.clone()),
            _ => None,
        };
        let listed_efforts = match &event {
            AgentEvent::ReasoningEffortsListed {
                config_id,
                options,
                selected,
                allow_default,
            } => Some((
                config_id.clone(),
                options.clone(),
                selected.clone(),
                *allow_default,
            )),
            _ => None,
        };
        let live_efforts = listed_efforts.as_ref().and_then(
            |(config_id, options, selected, allow_default)| {
                (!options.is_empty()).then(|| LiveEfforts {
                    options: options.clone(),
                    config_id: config_id.clone(),
                    selected: selected.clone(),
                    allow_default: *allow_default,
                })
            },
        );
        let changed_effort = match &event {
            AgentEvent::ReasoningEffortChanged { selected } => Some(selected.clone()),
            _ => None,
        };
        let listed_permission_modes = match &event {
            AgentEvent::PermissionModesListed {
                config_id,
                modes,
                current,
            } => Some((config_id.clone(), modes.clone(), *current)),
            _ => None,
        };
        let changed_permission_mode = match &event {
            AgentEvent::PermissionModeChanged { mode } => Some(*mode),
            _ => None,
        };
        let permission_request_succeeded = match &event {
            AgentEvent::PermissionModeRequestSucceeded { request_id } => {
                Some(request_id.clone())
            }
            _ => None,
        };
        let permission_request_failed = match &event {
            AgentEvent::PermissionModeRequestFailed {
                request_id,
                message,
                busy,
            } => Some((request_id.clone(), message.clone(), *busy)),
            _ => None,
        };
        let changes = self.apply_to_reducer(session_id, event);
        self.apply_changes(model, changes);
        let mut persist_selection = false;
        if let Some(models) = listed_models {
            model.models.set(models.clone());
            model.models_loaded.set(true);
            self.inner.with(|i| {
                if let Some(rt) = i.runtime.get_mut(&session_id) {
                    rt.catalog_source = CatalogSource::Live;
                    rt.awaiting_default_model = false;
                }
            });
            if self.resolve_session_model(&model) {
                persist_selection = true;
            }
            self.sync_effort_state(model);
            if let Some(kind) = session_kind {
                self.record_live_models(kind, models);
            }
        }
        if let Some(commands) = listed_commands {
            model.slash_commands.set(commands);
        }
        if let Some((config_id, options, server_selected, allow_default)) = listed_efforts {
            let existing = model.effort.with_untracked(|state| state.selected.clone());
            let selected = if options.is_empty() {
                existing.clone()
            } else {
                match &existing {
                    Some(current) if options.iter().any(|option| option.id == *current) => {
                        Some(current.clone())
                    }
                    _ => server_selected.clone(),
                }
            };
            if existing != selected {
                persist_selection = true;
            }
            let should_apply = !options.is_empty()
                && selected
                    .as_deref()
                    .is_some_and(|id| options.iter().any(|option| option.id == id))
                && selected != server_selected;
            model.effort.set(EffortState {
                options,
                selected: selected.clone(),
                allow_default,
                config_id,
            });
            if should_apply {
                if let Some(effort) = selected {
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
            }
        }
        if let (Some(kind), Some(efforts)) = (session_kind, live_efforts) {
            self.record_live_efforts(kind, efforts);
        }
        if let Some(selected) = changed_effort {
            let previous = model
                .effort
                .with_untracked(|state| state.selected.clone());
            if previous != selected {
                persist_selection = true;
            }
            model
                .effort
                .update(|state| state.selected = selected);
        }
        if let Some((config_id, modes, current)) = listed_permission_modes {
            let available = self.inner.with(|i| {
                let Some(rt) = i.runtime.get_mut(&session_id) else {
                    return None;
                };
                rt.permission_config_id = config_id;
                rt.agent_permission_modes = modes;
                rt.permission_capability_known = true;
                if current.is_some() {
                    rt.reported_permission_mode = current;
                }
                if rt.pending_permission_request.is_some() {
                    if let Some(current) = current {
                        rt.pending_permission_report = Some(current);
                    }
                }
                let provider_modes = rt.provider.permission_modes();
                let available: Vec<PermissionMode> = provider_modes
                    .iter()
                    .copied()
                    .filter(|mode| {
                        matches!(mode, PermissionMode::Ask | PermissionMode::FullAccess)
                            || rt.agent_permission_modes.contains(mode)
                    })
                    .collect();
                Some((
                    available,
                    rt.session_ready,
                    rt.pending_permission_request.is_some(),
                ))
            });
            if let Some((available, ready, pending)) = available {
                if !available.is_empty() {
                    model.permission_modes.set(available);
                }
                if ready && !pending {
                    if let Some(current) = current {
                        let previous = model.meta.get_untracked().permission_mode;
                        if previous != current {
                            model.meta.update(|m| m.permission_mode = current);
                            persist_selection = true;
                            if previous == PermissionMode::FullAccess
                                && current != PermissionMode::FullAccess
                            {
                                self.push_notice(
                                    session_id,
                                    model,
                                    tr(
                                        "The agent could not keep Full access; using its reported permission mode.",
                                        "智能体未能保持完全访问，已切换为其实际的权限模式。",
                                    )
                                    .to_owned(),
                                    NoticeTone::Warning,
                                );
                            }
                        }
                    }
                }
            }
        }
        if let Some(mode) = changed_permission_mode {
            let (ready, pending) = self
                .inner
                .with(|i| {
                    let Some(rt) = i.runtime.get_mut(&session_id) else {
                        return (false, false);
                    };
                    rt.reported_permission_mode = mode;
                    if rt.pending_permission_request.is_some() {
                        if let Some(mode) = mode {
                            rt.pending_permission_report = Some(mode);
                        }
                    }
                    (rt.session_ready, rt.pending_permission_request.is_some())
                });
            if ready && !pending {
                if let Some(mode) = mode {
                    let previous = model.meta.get_untracked().permission_mode;
                    if previous != mode {
                        model.meta.update(|m| m.permission_mode = mode);
                        persist_selection = true;
                        if previous == PermissionMode::FullAccess
                            && mode != PermissionMode::FullAccess
                        {
                            self.push_notice(
                                session_id,
                                model,
                                tr(
                                    "The agent could not keep Full access; using its reported permission mode.",
                                    "智能体未能保持完全访问，已切换为其实际的权限模式。",
                                )
                                .to_owned(),
                                NoticeTone::Warning,
                            );
                        }
                    }
                }
            }
        }
        if let Some(request_id) = permission_request_succeeded {
            enum Outcome {
                Ignore,
                Applied,
                Downgraded {
                    requested: PermissionMode,
                    reported: PermissionMode,
                },
            }
            let outcome = self
                .inner
                .with(|i| {
                    let Some(rt) = i.runtime.get_mut(&session_id) else {
                        return Outcome::Ignore;
                    };
                    let Some((pending_id, requested)) = rt.pending_permission_request.clone()
                    else {
                        return Outcome::Ignore;
                    };
                    if pending_id != request_id {
                        return Outcome::Ignore;
                    }
                    rt.pending_permission_request = None;
                    let report = rt.pending_permission_report.take();
                    if let Some(reported) = report {
                        if reported != requested {
                            return Outcome::Downgraded {
                                requested,
                                reported,
                            };
                        }
                    }
                    rt.reported_permission_mode = Some(requested);
                    Outcome::Applied
                });
            match outcome {
                Outcome::Ignore => {}
                Outcome::Applied => {
                    self.continue_after_permission_sync(session_id, model);
                }
                Outcome::Downgraded { requested, reported } => {
                    let desired = model.meta.get_untracked().permission_mode;
                    if desired == requested {
                        if desired != reported {
                            model.meta.update(|m| m.permission_mode = reported);
                            persist_selection = true;
                        }
                        self.push_notice(
                            session_id,
                            model,
                            tr(
                                "The agent could not keep the selected permission mode; using its reported mode.",
                                "智能体未能保持所选权限模式，已切换为其实际模式。",
                            )
                            .to_owned(),
                            NoticeTone::Warning,
                        );
                    }
                    self.continue_after_permission_sync(session_id, model);
                }
            }
        }
        if let Some((request_id, message, busy)) = permission_request_failed {
            enum Outcome {
                Ignore,
                Busy,
                Retry,
                RolledBack,
            }
            let outcome = self
                .inner
                .with(|i| {
                    let Some(rt) = i.runtime.get_mut(&session_id) else {
                        return Outcome::Ignore;
                    };
                    let matches = rt
                        .pending_permission_request
                        .as_ref()
                        .is_some_and(|(id, _)| id == &request_id);
                    if !matches {
                        return Outcome::Ignore;
                    }
                    let (_, requested) = rt.pending_permission_request.take().unwrap();
                    if let Some(reported) = rt.pending_permission_report.take() {
                        rt.reported_permission_mode = Some(reported);
                    }
                    let desired = rt.model.meta.get_untracked().permission_mode;
                    if busy {
                        rt.permission_retry_on_idle = true;
                        return Outcome::Busy;
                    }
                    rt.permission_retry_on_idle = false;
                    if desired != requested {
                        return Outcome::Retry;
                    }
                    let fallback = rt.reported_permission_mode.unwrap_or_else(|| {
                        let default = rt.provider.default_permission_mode();
                        if rt
                            .model
                            .permission_modes
                            .with_untracked(|modes| modes.contains(&default))
                        {
                            default
                        } else {
                            PermissionMode::Ask
                        }
                    });
                    if fallback != desired {
                        rt.model.meta.update(|m| m.permission_mode = fallback);
                        return Outcome::RolledBack;
                    }
                    Outcome::Ignore
                });
            match outcome {
                Outcome::Ignore => {}
                Outcome::Busy => {}
                Outcome::Retry => {
                    self.continue_after_permission_sync(session_id, model);
                }
                Outcome::RolledBack => {
                    persist_selection = true;
                    self.push_notice(session_id, model, message, NoticeTone::Warning);
                    self.continue_after_permission_sync(session_id, model);
                }
            }
        }
        // A provider may learn its session id from any event (e.g. Pi's
        // get_state response); mirror it into the metadata when it changes.
        let learned_session_id = self.inner.with(|i| {
            let rt = i.runtime.get(&session_id)?;
            let id = rt.reducer.session_id()?.to_owned();
            let current = rt.model.meta.get_untracked().session_id;
            (current.as_deref() != Some(id.as_str())).then_some(id)
        });
        if let Some(id) = learned_session_id {
            model.meta.update(|m| m.session_id = Some(id));
            persist_selection = true;
        }
        if session_started {
            let apply_pending = self.inner.with(|i| {
                let Some(rt) = i.runtime.get_mut(&session_id) else {
                    return None;
                };
                rt.session_ready = true;
                let mut permission_fallback = false;
                if rt.provider.defers_permission_mode_until_session() {
                    let desired = rt.model.meta.get_untracked().permission_mode;
                    let supported = if rt.permission_capability_known {
                        rt.model
                            .permission_modes
                            .with_untracked(|modes| modes.contains(&desired))
                    } else {
                        let baseline: Vec<PermissionMode> = rt
                            .provider
                            .permission_modes()
                            .iter()
                            .copied()
                            .filter(|mode| {
                                matches!(mode, PermissionMode::Ask | PermissionMode::FullAccess)
                            })
                            .collect();
                        rt.model.permission_modes.set(baseline.clone());
                        baseline.contains(&desired)
                    };
                    if !supported {
                        rt.model
                            .meta
                            .update(|m| m.permission_mode = PermissionMode::Ask);
                        permission_fallback = true;
                    }
                }
                let id = rt
                    .model
                    .meta
                    .get_untracked()
                    .session_id
                    .or_else(|| rt.reducer.session_id().map(str::to_owned));
                let model_line = match (rt.pending_model.take(), id.as_deref()) {
                    (Some(pending), Some(id)) => rt.provider.set_model_line(Some(id), &pending),
                    (Some(pending), None) => {
                        rt.pending_model = Some(pending);
                        None
                    }
                    _ => None,
                };
                let effort_line = if rt.provider.defers_effort_until_session()
                    && (model_line.is_none() || !rt.provider.effort_tracks_model_config())
                {
                    let state = rt.model.effort.get_untracked();
                    match (state.selected.clone(), id.as_deref()) {
                        (Some(effort), Some(id)) if state.supports(&effort) => {
                            rt.provider.set_reasoning_effort_line(
                                Some(id),
                                state.config_id.as_deref(),
                                &effort,
                            )
                        }
                        _ => None,
                    }
                } else {
                    None
                };
                Some((rt.process.clone(), model_line, effort_line, permission_fallback))
            });
            let mut permission_fallback = false;
            if let Some((process, model_line, effort_line, fallback)) = apply_pending {
                if let Some(process) = process {
                    if let Some(line) = model_line {
                        process.send_line(line);
                    }
                    if let Some(line) = effort_line {
                        process.send_line(line);
                    }
                }
                permission_fallback = fallback;
            }
            if permission_fallback {
                persist_selection = true;
                self.push_notice(
                    session_id,
                    model,
                    tr(
                        "This agent does not support the selected permission mode; using Default permissions.",
                        "该智能体不支持所选权限模式，已切换为默认权限。",
                    )
                    .to_owned(),
                    NoticeTone::Warning,
                );
            }
            let permission_pending = self.send_permission_mode_if_needed(session_id);
            if !permission_pending {
                self.flush_pending_texts(session_id, model);
            }
        }
        if let Some(turn_id) = started_turn {
            self.inner.with(|i| {
                if let Some(rt) = i.runtime.get_mut(&session_id) {
                    rt.current_turn_id = Some(turn_id);
                }
            });
        }
        // Likewise for the model the provider reports as current: only fill it
        // in while the user has not picked one.
        let observed_model = self.inner.with(|i| {
            i.runtime
                .get(&session_id)
                .and_then(|rt| rt.reducer.model().map(str::to_owned))
        });
        if let Some(observed) = observed_model {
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
                persist_selection = true;
            }
            self.sync_effort_state(model);
        }

        let mut saved_on_turn = false;
        let mut turn_had_no_usage = false;
        if let Some(finished) = turn {
            let cost = finished.total_cost_usd;
            let context_tokens = finished.usage.context_tokens();
            turn_had_no_usage = context_tokens.is_none();
            let context_window = self.resolve_context_window(model, finished.context_window);
            if let Some(metrics) = finished_metrics.as_ref() {
                if let Some(slot) = model
                    .items
                    .with_untracked(|items| items.last().copied())
                {
                    if matches!(slot.data.get_untracked(), ItemData::TurnResult(_)) {
                        slot.data.update(|data| {
                            if let ItemData::TurnResult(summary) = data {
                                if metrics.output_tokens > 0 {
                                    summary.output_tokens = Some(metrics.output_tokens);
                                }
                                summary.speed_tps = metrics.speed_tps;
                            }
                        });
                    }
                }
                model.stats.update(|stats| {
                    stats.turns = stats.turns.saturating_add(1);
                    stats.input_tokens = stats
                        .input_tokens
                        .saturating_add(finished.usage.input_tokens);
                    stats.output_tokens = stats
                        .output_tokens
                        .saturating_add(metrics.output_tokens);
                    stats.cache_read_tokens = stats
                        .cache_read_tokens
                        .saturating_add(finished.usage.cache_read_input_tokens);
                    stats.cache_creation_tokens = stats
                        .cache_creation_tokens
                        .saturating_add(finished.usage.cache_creation_input_tokens);
                    stats.generation_ms = stats
                        .generation_ms
                        .saturating_add(metrics.generation_ms);
                    stats.last_output_tokens = Some(metrics.output_tokens);
                    stats.last_generation_ms = Some(metrics.generation_ms);
                    stats.last_speed_tps = metrics.speed_tps;
                    if let Some(speed) = metrics.speed_tps {
                        stats.peak_speed_tps = Some(
                            stats
                                .peak_speed_tps
                                .map_or(speed, |peak| peak.max(speed)),
                        );
                    }
                    stats.live_output_tokens = None;
                    stats.live_active_ms = None;
                    stats.live_speed_tps = None;
                });
            }
            self.inner.with(|i| {
                if let Some(rt) = i.runtime.get_mut(&session_id) {
                    rt.current_turn_id = None;
                }
            });
            model.meta.update(|m| {
                m.status = SessionStatus::Idle;
                m.updated_at = now_unix_millis();
                if let Some(cost) = cost {
                    m.cost_usd = Some(cost);
                }
                if let Some(tokens) = context_tokens {
                    m.context_tokens = Some(tokens);
                    m.context_ratio = None;
                }
                if let Some(window) = context_window {
                    m.context_window = Some(window);
                }
            });
            if let Some(workspace) = self.workspaces_signal().with_untracked(|list| {
                list.iter().copied().find(|workspace| {
                    workspace
                        .sessions
                        .with_untracked(|sessions| sessions.iter().any(|entry| entry.id == session_id))
                })
            }) {
                self.refresh_git_checkout(workspace);
            }
            if let Some(stored_id) = finished.session_id.clone() {
                let recorded = self.inner.with(|i| {
                    if let Some(rt) = i.runtime.get_mut(&session_id) {
                        rt.reducer.set_session_id(stored_id.clone());
                        rt.model
                    } else {
                        model
                    }
                });
                recorded.meta.update(|m| m.session_id = Some(stored_id));
            }
            // Persist when the session id changes / a new session finishes a turn.
            self.save_state();
            saved_on_turn = true;
            if !finished.is_error {
                self.maybe_refine_title_after_turn(session_id, model);
            }
            let active = self.active_session().map(|s| s.id) == Some(session_id);
            let focused = window_state().map(|s| s.focused).unwrap_or(true);
            if !focused || !active {
                model.attention.set(true);
            }
            let name = model.meta.get_untracked().provider.display_name();
            self.maybe_notify(
                session_id,
                &format!("agent-done-{session_id}"),
                &format!("{name} {}", tr("finished a turn", "已完成本轮")),
                &model.meta.get_untracked().title,
            );
            self.resume_permission_mode_after_turn(session_id, model);
        }
        if turn_had_no_usage {
            self.refresh_history_usage(session_id);
        }
        if persist_selection && !saved_on_turn {
            self.save_state();
        }
        true
    }

    pub(super) fn push_notice(
        &self,
        session_id: SessionId,
        model: SessionModel,
        text: String,
        tone: NoticeTone,
    ) {
        let changes = self.inner.with(|i| {
            i.runtime
                .get_mut(&session_id)
                .map(|rt| rt.reducer.apply(AgentEvent::Notice { text, tone }))
                .unwrap_or_default()
        });
        self.apply_changes(model, changes);
    }

    fn apply_to_reducer(&self, session_id: SessionId, event: AgentEvent) -> Vec<Change> {
        self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return Vec::new();
            };
            rt.reducer.apply(event)
        })
    }

    fn maybe_notify(&self, session_id: SessionId, id: &str, title: &str, body: &str) {
        let focused = window_state().map(|s| s.focused).unwrap_or(true);
        let active = self.active_session().map(|s| s.id) == Some(session_id);
        if focused && active {
            return;
        }
        let notification = Notification::new(id.to_owned(), title.to_owned(), body.to_owned());
        spawn(async move {
            let permission = notification_permission().await;
            let permission =
                if permission == nsh_core::notifications::NotificationPermission::Default {
                    request_notification_permission().await
                } else {
                    permission
                };
            if permission == nsh_core::notifications::NotificationPermission::Granted {
                let _ = show_notification(notification).await;
            }
        });
    }

    /// Window focus changed: clear the active session's attention flag when returning to the foreground.
    pub fn on_window_focus(&self, focused: bool) {
        if !focused {
            return;
        }
        self.refresh_active_git_checkout();
        self.inner.with(|i| i.file_index.borrow_mut().clear());
        if let Some(session) = self.active_session() {
            if session.attention.get_untracked() {
                session.attention.set(false);
            }
        }
    }

    /// Context window precedence: the turn's own report (Claude's
    /// `modelUsage.contextWindow`), the selected/observed model entry, the
    /// provider catalog, then the model's catalog metadata.
    pub(super) fn resolve_context_window(&self, model: SessionModel, reported: Option<u64>) -> Option<u64> {
        if let Some(window) = reported.filter(|window| *window > 0) {
            return Some(window);
        }
        let meta = model.meta.get_untracked();
        if let Some(window) = meta
            .model
            .as_ref()
            .and_then(|selected| selected.context_window)
            .filter(|window| *window > 0)
        {
            return Some(window);
        }
        let selected = meta.model.as_ref().map(ModelInfo::key);
        let by_catalog = model.models.with_untracked(|catalog| {
            catalog
                .iter()
                .find(|entry| {
                    selected.as_deref() == Some(entry.key().as_str())
                        || meta
                            .model
                            .as_ref()
                            .is_some_and(|current| current.id == entry.id)
                })
                .and_then(|entry| entry.context_window)
        });
        by_catalog.filter(|window| *window > 0)
    }

    /// Record streamed output text for the live token-speed estimate.
    fn record_stream_chunk(
        &self,
        session_id: SessionId,
        model: SessionModel,
        chars: u64,
        delta: bool,
    ) {
        if chars == 0 {
            return;
        }
        let now = Instant::now();
        let live = self.inner.with(|i| {
            let rt = i.runtime.get_mut(&session_id)?;
            if !delta && rt.turn_metrics.streamed_chars > 0 {
                return None;
            }
            let metrics = &mut rt.turn_metrics;
            if let Some(last) = metrics.last_delta_at {
                let gap_ms = now.duration_since(last).as_secs_f64() * 1000.0;
                if gap_ms <= 1500.0 {
                    metrics.active_ms += gap_ms;
                }
            }
            metrics.last_delta_at = Some(now);
            metrics.streamed_chars = metrics.streamed_chars.saturating_add(chars);
            let tokens = ((metrics.streamed_chars as f64) / 4.0).max(1.0);
            let tps = (metrics.active_ms >= 50.0)
                .then(|| tokens / (metrics.active_ms / 1000.0));
            Some((
                tokens.round() as u64,
                metrics.active_ms.round() as u64,
                tps,
            ))
        });
        if let Some((tokens, active_ms, tps)) = live {
            model.stats.update(|stats| {
                stats.live_output_tokens = Some(tokens);
                stats.live_active_ms = Some(active_ms);
                stats.live_speed_tps = tps;
            });
        }
    }

    /// Turn the streamed metrics of a finishing turn into token speed.
    fn take_finished_metrics(
        &self,
        session_id: SessionId,
        finished: &TurnFinished,
    ) -> Option<FinishedTurnMetrics> {
        let (metrics, started_at) = self.inner.with(|i| {
            let rt = i.runtime.get_mut(&session_id)?;
            let metrics = std::mem::take(&mut rt.turn_metrics);
            let started_at = rt.turn_started_at.take();
            Some((metrics, started_at))
        })?;
        let estimated = ((metrics.streamed_chars as f64) / 4.0).ceil() as u64;
        let output_tokens = if finished.usage.output_tokens > 0 {
            finished.usage.output_tokens
        } else {
            estimated
        };
        let fallback_ms = finished
            .duration_ms
            .or_else(|| started_at.map(|started| started.elapsed().as_millis() as u64))
            .unwrap_or(0);
        let generation_ms = if metrics.active_ms >= 50.0 {
            metrics.active_ms.round() as u64
        } else {
            fallback_ms
        };
        let speed_tps = (generation_ms > 0 && output_tokens > 0).then(|| {
            output_tokens as f64 / (generation_ms as f64 / 1000.0)
        });
        Some(FinishedTurnMetrics {
            output_tokens,
            generation_ms,
            speed_tps,
        })
    }

    pub(super) fn clear_live_speed(&self, session_id: SessionId, model: SessionModel) {
        self.inner.with(|i| {
            if let Some(rt) = i.runtime.get_mut(&session_id) {
                rt.turn_metrics = TurnMetrics::default();
                rt.turn_started_at = None;
            }
        });
        model.stats.update(|stats| {
            stats.live_output_tokens = None;
            stats.live_active_ms = None;
            stats.live_speed_tps = None;
        });
    }

    pub(super) fn apply_changes(&self, model: SessionModel, changes: Vec<Change>) {
        let owner = self.owner;
        apply_changes(owner, model, changes, || self.next_item_key());
    }
}

fn apply_changes(
    owner: Owner,
    model: SessionModel,
    changes: Vec<Change>,
    mut next_key: impl FnMut() -> u64,
) {
    let refresh_active_output = changes
        .iter()
        .any(|change| !matches!(change, Change::AppendText { .. }));
    for change in changes {
        match change {
            Change::Append(item) => {
                let id = item.id();
                let key = next_key();
                let open = matches!(
                    &item,
                    Item::Tool { tool, .. }
                        if !tool.images.is_empty() && tool.status != ToolStatus::Failed
                );
                let started_at = Instant::now();
                let slot = owner.run(|| ItemSlot {
                    key,
                    id,
                    data: signal(ItemData::from_item(item)),
                    open: signal(open),
                    fold: signal(None),
                    started_at: Some(started_at),
                    finished_at: signal(None),
                });
                model.items.update(|list| list.push(slot));
            }
            Change::AppendText { id, text } => {
                if let Some(slot) = slot_for(model, id) {
                    slot.data.update(|data| match data {
                        ItemData::Assistant { text: existing, .. }
                        | ItemData::Thinking { text: existing, .. } => existing.push_str(&text),
                        _ => {}
                    });
                }
            }
            Change::FinalizeText { id, text } => {
                if let Some(slot) = slot_for(model, id) {
                    slot.data.update(|data| match data {
                        ItemData::Assistant {
                            text: existing,
                            streaming,
                        } => {
                            *existing = text;
                            *streaming = false;
                        }
                        ItemData::Thinking {
                            text: existing,
                            streaming,
                            started_at,
                            duration_ms,
                        } => {
                            *existing = text;
                            *streaming = false;
                            if let Some(start) = started_at.take() {
                                *duration_ms = Some(start.elapsed().as_millis() as u64);
                            }
                        }
                        _ => {}
                    });
                    mark_finished(slot);
                }
            }
            Change::StopStreaming { id } => {
                if let Some(slot) = slot_for(model, id) {
                    slot.data.update(|data| match data {
                        ItemData::Assistant { streaming, .. } => *streaming = false,
                        ItemData::Thinking {
                            streaming,
                            started_at,
                            duration_ms,
                            ..
                        } => {
                            *streaming = false;
                            if let Some(start) = started_at.take() {
                                *duration_ms = Some(start.elapsed().as_millis() as u64);
                            }
                        }
                        _ => {}
                    });
                    mark_finished(slot);
                }
            }
            Change::Tool {
                id,
                status,
                result,
                images,
                is_error,
            } => {
                if let Some(slot) = slot_for(model, id) {
                    let has_images = images.as_ref().is_some_and(|images| !images.is_empty());
                    slot.data.update(|data| {
                        if let ItemData::Tool(tool) = data {
                            tool.status = status;
                            if let Some(result) = result {
                                tool.result = Some(result);
                            }
                            if let Some(images) = images {
                                tool.images = images;
                            }
                            tool.is_error = is_error;
                        }
                    });
                    if has_images && status != ToolStatus::Failed && !slot.open.get_untracked() {
                        slot.open.set(true);
                    }
                    if status.is_terminal() {
                        mark_finished(slot);
                    }
                }
            }
        }
    }
    if refresh_active_output {
        let active = model.items.with_untracked(|slots| {
            slots.iter().any(|slot| match slot.data.get_untracked() {
                ItemData::Assistant { streaming: true, .. }
                | ItemData::Thinking { streaming: true, .. } => true,
                ItemData::Tool(tool) => matches!(
                    tool.status,
                    ToolStatus::Running | ToolStatus::AwaitingPermission
                ),
                _ => false,
            })
        });
        if model.active_output.with_untracked(|current| *current) != active {
            model.active_output.set(active);
        }
    }
}

/// Record when a live step reached its terminal state (kept across copies via signal).
fn mark_finished(slot: ItemSlot) {
    if slot.finished_at.with_untracked(|finished| finished.is_none()) {
        slot.finished_at.set(Some(Instant::now()));
    }
}

fn slot_for(model: SessionModel, id: u64) -> Option<ItemSlot> {
    model
        .items
        .with_untracked(|list| list.get(id.saturating_sub(1) as usize).copied())
}
