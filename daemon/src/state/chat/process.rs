//! Session process lifecycle: spawn, interrupt and pending prompt delivery.

use super::super::*;

impl Store {
    /// Send prompts queued while the session handshake or a permission-mode
    /// write was still in flight.
    pub(in crate::state) fn flush_pending_texts(&self, session_id: SessionId, model: SessionModel) {
        let blocked = self.inner.with(|i| {
            i.runtime.get(&session_id).is_some_and(|rt| {
                rt.pending_permission_request.is_some()
                    || rt.permission_retry_on_idle
                    || (rt.provider.reports_model_switch() && !rt.model_switches.is_empty())
            })
        });
        if blocked {
            return;
        }
        let effort_choice = self.effective_effort(model);
        let (process, lines) = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return (None, Vec::new());
            };
            if rt.pending_texts.is_empty() || !rt.session_ready {
                return (None, Vec::new());
            }
            let stored_id = rt
                .reducer
                .session_id()
                .map(str::to_owned)
                .or_else(|| rt.model.meta.get_untracked().session_id);
            let Some(stored_id) = stored_id else {
                return (None, Vec::new());
            };
            let texts = std::mem::take(&mut rt.pending_texts);
            let model_choice = rt.model.meta.get_untracked().model;
            let lines: Vec<String> = texts
                .into_iter()
                .filter_map(|pending| {
                    rt.provider.user_message_line_with_attachments(
                        &pending.text,
                        &pending.attachments,
                        Some(&stored_id),
                        model_choice.as_ref(),
                        effort_choice.as_deref(),
                    )
                })
                .collect();
            (rt.process.clone(), lines)
        });
        if let Some(process) = process {
            for line in lines {
                process.send_line(line);
            }
        }
    }

    /// Make sure the session has a live process; otherwise spawn one with the cwd and Claude session id.
    pub(in crate::state) fn ensure_process(&self, session_id: SessionId) -> bool {
        let (cwd, resume, generation, prov, launch_effort, launch_permission_mode) =
            match self.plan_process_spawn(session_id) {
                ProcessAction::Ready => return true,
                ProcessAction::Missing => return false,
                ProcessAction::Spawn {
                    cwd,
                    resume,
                    generation,
                    provider,
                    launch_effort,
                    launch_permission_mode,
                } => (
                    cwd,
                    resume,
                    generation,
                    provider,
                    launch_effort,
                    launch_permission_mode,
                ),
            };
        let model_choice = self
            .session_model(session_id)
            .and_then(|session| session.meta.get_untracked().model);
        let launch = self.agent_launch_config(prov.kind());
        let proxy = self.proxy_config();
        let mut resolved = provider::resolve_launch(
            prov,
            &launch,
            detect::detected_path(prov.kind()).map(|path| path.to_string_lossy().into_owned()),
            resume.as_deref(),
            launch_effort.as_deref(),
            launch_permission_mode,
            proxy.as_ref(),
        );
        // After the user's own arguments, so the session's choice wins.
        if let Some(model) = &model_choice {
            resolved.args.extend(prov.model_launch_args(model));
        }
        let adapter = prov.adapter_for(resume.as_deref(), &launch);
        let (handle, events) = spawn_process(
            resolved.program,
            resolved.args,
            resolved.env,
            resolved.env_unset,
            cwd.clone(),
            adapter,
        );
        self.send_startup_lines(
            session_id,
            prov,
            &handle,
            &cwd,
            resume.as_deref(),
            model_choice.as_ref(),
            launch_permission_mode,
            &launch,
        );
        let stored = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return false;
            };
            rt.process = Some(handle);
            rt.model_switches.clear();
            rt.session_ready = false;
            rt.spawned_effort = launch_effort;
            rt.spawned_permission_mode = Some(launch_permission_mode);
            true
        });
        if !stored {
            return false;
        }
        let store = *self;
        self.owner.run(|| {
            spawn(async move {
                let mut events = events;
                while let Some(event) = events.recv().await {
                    if !store.handle_runtime_event(session_id, generation, event) {
                        break;
                    }
                }
            });
        });
        true
    }

    /// Decide whether the session reuses its live process or needs a new spawn.
    fn plan_process_spawn(&self, session_id: SessionId) -> ProcessAction {
        self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return ProcessAction::Missing;
            };
            let desired_effort = if rt.provider.effort_in_launch_args() {
                rt.model.effort.get_untracked().selected.clone()
            } else {
                None
            };
            let desired_permission_mode = rt.model.meta.get_untracked().permission_mode;
            if rt.process.is_some() {
                let permission_switch_pending = rt.pending_permission_request.is_some()
                    && !rt.provider.defers_permission_mode_until_session();
                if needs_respawn(
                    rt.provider.effort_in_launch_args(),
                    rt.spawned_effort.as_deref(),
                    desired_effort.as_deref(),
                    rt.provider.permission_mode_at_start(),
                    rt.spawned_permission_mode,
                    desired_permission_mode,
                    permission_switch_pending,
                ) {
                    // The launch-arg/handshake provider (Claude, Codex) needs a
                    // fresh process to carry the new effort or permission mode;
                    // the next spawn resumes its session.
                    rt.process = None;
                    rt.session_ready = false;
                    rt.spawned_effort = None;
                    rt.spawned_permission_mode = None;
                    rt.pending_permission_request = None;
                    rt.pending_permission_report = None;
                    rt.reported_permission_mode = None;
                    rt.permission_retry_on_idle = false;
                } else {
                    return ProcessAction::Ready;
                }
            }
            let generation = i.next_generation;
            i.next_generation += 1;
            rt.generation = generation;
            let resume = rt
                .model
                .meta
                .get_untracked()
                .session_id
                .or_else(|| rt.reducer.session_id().map(str::to_owned));
            ProcessAction::Spawn {
                cwd: rt.cwd.clone(),
                resume,
                generation,
                provider: rt.provider,
                launch_effort: desired_effort,
                launch_permission_mode: desired_permission_mode,
            }
        })
    }

    /// Send the startup frames of a freshly spawned process: provider initial
    /// lines, command request, and pending model/effort switches that do not
    /// need a session id yet.
    #[allow(clippy::too_many_arguments)]
    fn send_startup_lines(
        &self,
        session_id: SessionId,
        prov: &'static dyn Provider,
        handle: &crate::agent::runtime::ChildHandle,
        cwd: &Path,
        resume: Option<&str>,
        model_choice: Option<&ModelInfo>,
        launch_permission_mode: PermissionMode,
        launch: &LaunchConfig,
    ) {
        for line in
            prov.initial_lines_for(cwd, resume, model_choice, launch_permission_mode, launch)
        {
            handle.send_line(line);
        }
        if let Some(line) = prov.commands_request_line() {
            handle.send_line(line);
        }
        // A model picked before the process existed takes effect right away for
        // protocols that can switch before the session id is known. ACP waits
        // for `SessionStarted` so `session/set_model` has a session id.
        if !prov.defers_model_until_session() {
            let pending = self.inner.with(|i| {
                i.runtime
                    .get_mut(&session_id)
                    .and_then(|rt| rt.pending_model.take())
            });
            // A model carried by the launch arguments needs no switch.
            if let Some(model) = pending
                && prov.model_launch_args(&model).is_empty()
                && let Some(line) = prov.set_model_line(resume, &model)
            {
                handle.send_line(line);
            }
        }
        // A live effort command that does not need a session id (Pi) can be
        // sent right after startup; ACP waits for SessionStarted.
        if !prov.effort_in_launch_args() && !prov.defers_effort_until_session() {
            let selected = self.inner.with(|i| {
                let state = i.runtime.get(&session_id)?.model.effort.get_untracked();
                state.selected.map(|effort| (effort, state.config_id))
            });
            if let Some((effort, config_id)) = selected
                && let Some(line) =
                    prov.set_reasoning_effort_line(resume, config_id.as_deref(), &effort)
            {
                handle.send_line(line);
            }
        }
    }

    /// Stop the current turn of the active session (sends interrupt to the CLI).
    pub fn stop_active(&self) {
        let Some(session) = self.active_session() else {
            return;
        };
        self.stop_session(session.id);
    }

    pub fn stop_session(&self, session_id: SessionId) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let pending = model.permission.get_untracked();
        // Deny any pending approval first to unblock the CLI, then interrupt.
        let changes = self.inner.with(|i| {
            let rt = i.runtime.get_mut(&session_id)?;
            let thread_id = rt
                .reducer
                .session_id()
                .map(str::to_owned)
                .or_else(|| rt.model.meta.get_untracked().session_id);
            let turn_id = rt.current_turn_id.clone();
            let process = rt.process.clone();
            if let Some(process) = process {
                if let Some(pending) = &pending {
                    if pending.kind == PermissionKind::Question && rt.pending_question.is_some() {
                        let via_permission = rt
                            .pending_question
                            .as_ref()
                            .is_some_and(|batch| batch.via_permission);
                        for line in rt.provider.question_lines(&provider::QuestionAnswer {
                            request_id: &pending.request_id,
                            raw_id: pending.raw_id.as_ref(),
                            input: &pending.input,
                            answers: None,
                            session_id: thread_id.as_deref(),
                            tool_use_id: pending.tool_use_id.as_deref(),
                            via_permission,
                        }) {
                            process.send_line(line);
                        }
                    } else if let Some(line) =
                        rt.provider.permission_line(&provider::PermissionAnswer {
                            request_id: &pending.request_id,
                            raw_id: pending.raw_id.as_ref(),
                            input: &pending.input,
                            options: &pending.options,
                            allow: false,
                            always: false,
                            selected: None,
                            message: "The user stopped this turn.",
                            permission_suggestions: &[],
                        })
                    {
                        process.send_line(line);
                    }
                }
                if let Some(line) = rt
                    .provider
                    .interrupt_line(thread_id.as_deref(), turn_id.as_deref())
                {
                    process.send_line(line);
                }
            }
            rt.pending_question = None;
            Some(rt.reducer.stop())
        });
        if let Some(changes) = changes {
            self.apply_changes(model, changes);
        }
        model.permission.set(None);
        self.clear_live_speed(session_id, model);
        if !model.queue.with_untracked(Vec::is_empty) || self.steer_pending(session_id) {
            model.queue_paused.set(true);
        }
    }
}

/// Whether a live process must be replaced to pick up launch-time effort or
/// permission-mode changes.
fn needs_respawn(
    effort_in_launch_args: bool,
    spawned_effort: Option<&str>,
    desired_effort: Option<&str>,
    permission_mode_at_start: bool,
    spawned_permission_mode: Option<PermissionMode>,
    desired_permission_mode: PermissionMode,
    permission_switch_pending: bool,
) -> bool {
    let effort_changed = effort_in_launch_args && spawned_effort != desired_effort;
    let permission_mode_changed = permission_mode_at_start
        && spawned_permission_mode != Some(desired_permission_mode)
        && !permission_switch_pending;
    effort_changed || permission_mode_changed
}

/// Outcome of deciding whether a session needs a process spawn.
enum ProcessAction {
    Ready,
    Spawn {
        cwd: PathBuf,
        resume: Option<String>,
        generation: u64,
        provider: &'static dyn Provider,
        launch_effort: Option<String>,
        launch_permission_mode: PermissionMode,
    },
    Missing,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::events::PermissionMode::{Ask, FullAccess};

    #[test]
    fn respawns_only_when_launch_time_options_change() {
        assert!(!needs_respawn(
            false,
            Some("high"),
            None,
            false,
            None,
            FullAccess,
            false
        ));
        assert!(!needs_respawn(
            true,
            Some("high"),
            Some("high"),
            false,
            None,
            Ask,
            false
        ));
        assert!(needs_respawn(
            true,
            Some("high"),
            Some("low"),
            false,
            None,
            Ask,
            false
        ));
        assert!(needs_respawn(
            true,
            Some("high"),
            None,
            false,
            None,
            Ask,
            false
        ));
        assert!(!needs_respawn(true, None, None, false, None, Ask, false));
        assert!(!needs_respawn(
            false,
            None,
            None,
            true,
            Some(FullAccess),
            FullAccess,
            false
        ));
        assert!(needs_respawn(
            false,
            None,
            None,
            true,
            Some(FullAccess),
            Ask,
            false
        ));
        assert!(!needs_respawn(
            false,
            None,
            None,
            true,
            Some(FullAccess),
            Ask,
            true
        ));
        assert!(needs_respawn(false, None, None, true, None, Ask, false));
    }
}
