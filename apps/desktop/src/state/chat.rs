//! Session actions: composing, sending, process lifecycle, approvals and provider/model controls.

use super::helpers::now_unix_millis;
use super::*;

impl Store {
    /// Send what is in the active session's composer draft.
    pub fn send_composer(&self) {
        let Some(workspace) = self.active_workspace() else {
            return;
        };
        let Some(session) = self.active_session() else {
            self.new_session();
            return;
        };
        let draft = session.draft.get_untracked();
        if draft.is_empty() {
            return;
        }
        let text = draft.text.trim().to_owned();
        if draft.attachments.is_empty() {
            if let Some((name, _args)) = composer::parse_leading_slash(&text) {
                if let Some(command) = composer::local_command(name) {
                    match command.name {
                        "help" => {
                            let mut lines = vec![tr("Available commands:", "可用命令：")];
                            for command in composer::LOCAL_COMMANDS {
                                lines.push(format!("/{} — {}", command.name, command.description()));
                            }
                            for command in session.slash_commands.get_untracked() {
                                let description = if command.description.is_empty() {
                                    tr("Agent command", "智能体命令")
                                } else {
                                    command.description.clone()
                                };
                                lines.push(format!("/{} — {description}", command.name));
                            }
                            lines.push(tr(
                                "Type @ to mention a workspace file.",
                                "输入 @ 可引用工作区文件。",
                            ));
                            self.push_notice(
                                session.id,
                                session,
                                lines.join("\n"),
                                NoticeTone::Info,
                            );
                        }
                        "context" => {
                            let meta = session.meta.get_untracked();
                            let message = match (meta.context_tokens, meta.context_window) {
                                (Some(tokens), Some(window)) if window > 0 => {
                                    let pct =
                                        ((tokens as f64 / window as f64) * 100.0).round() as u64;
                                    format!(
                                        "{}: {tokens} / {window} tokens ({pct}%)",
                                        tr("Context", "上下文")
                                    )
                                }
                                (Some(tokens), _) => {
                                    format!("{}: {tokens} tokens", tr("Context", "上下文"))
                                }
                                _ => tr(
                                    "No context data yet — send a message first.",
                                    "暂无上下文数据——请先发送一条消息。",
                                ),
                            };
                            self.push_notice(
                                session.id,
                                session,
                                message,
                                NoticeTone::Info,
                            );
                        }
                        "clear" => {
                            self.new_session();
                        }
                        "model" => {
                            self.push_notice(
                                session.id,
                                session,
                                tr(
                                    "Choose a model from the Model selector.",
                                    "请从模型选择器中选择一个模型。",
                                ),
                                NoticeTone::Info,
                            );
                        }
                        _ => {}
                    }
                    session.draft.update(ComposerDraft::clear);
                    return;
                }
            }
        }
        let _ = workspace;
        let attachments = draft.attachments.clone();
        if self.send_message_with_attachments(session.id, &text, attachments) {
            session.draft.update(ComposerDraft::clear);
        }
    }

    /// Send a user message to a session. Returns whether it was sent.
    pub fn send_message(&self, session_id: SessionId, text: &str) -> bool {
        self.send_message_with_attachments(session_id, text, Vec::new())
    }

    /// Queue a phone prompt to be sent when the active turn finishes.
    pub fn queue_message(&self, session_id: SessionId, text: &str) -> bool {
        let text = text.trim();
        if text.is_empty() {
            return false;
        }
        let Some(model) = self.session_model(session_id) else {
            return false;
        };
        let mut queued = false;
        model.queued.update(|queue| {
            if queue.len() < 8 {
                queue.push(text.to_owned());
                queued = true;
            }
        });
        queued
    }

    /// Send the next queued prompt after a turn settles.
    pub(super) fn drain_queued(&self, session_id: SessionId) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let next = model.queued.with_untracked(|queue| queue.first().cloned());
        let Some(text) = next else {
            return;
        };
        model.queued.update(|queue| {
            if !queue.is_empty() {
                queue.remove(0);
            }
        });
        if !self.send_message(session_id, &text) {
            model.queued.update(|queue| queue.insert(0, text));
        }
    }

    /// Sends a permission-mode switch to an ACP agent when the desired mode
    /// differs from the reported one and the agent advertises it natively.
    /// Returns whether a mode write is still pending (in flight or deferred
    /// until the running turn settles), which holds user prompts.
    pub(super) fn send_permission_mode_if_needed(&self, session_id: SessionId) -> bool {
        let action = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return (None, false);
            };
            if !rt.provider.defers_permission_mode_until_session() || !rt.session_ready {
                return (None, false);
            }
            if rt.pending_permission_request.is_some() {
                return (None, true);
            }
            let desired = rt.model.meta.get_untracked().permission_mode;
            if rt.permission_retry_on_idle {
                if rt.reported_permission_mode == Some(desired) {
                    rt.permission_retry_on_idle = false;
                    return (None, false);
                }
                return (None, true);
            }
            if rt.reported_permission_mode == Some(desired) {
                return (None, false);
            }
            if !rt.agent_permission_modes.contains(&desired) {
                return (None, false);
            }
            let Some(process) = rt.process.clone() else {
                return (None, false);
            };
            let stored_id = rt
                .model
                .meta
                .get_untracked()
                .session_id
                .or_else(|| rt.reducer.session_id().map(str::to_owned));
            let Some(stored_id) = stored_id else {
                return (None, false);
            };
            let Some((request_id, line)) = rt.provider.set_permission_mode_line(
                Some(&stored_id),
                rt.permission_config_id.as_deref(),
                desired,
            ) else {
                return (None, false);
            };
            rt.pending_permission_request = Some((request_id, desired));
            rt.pending_permission_report = None;
            (Some((process, line)), true)
        });
        if let Some((process, line)) = action.0 {
            process.send_line(line);
        }
        action.1
    }

    /// Retry a permission-mode write deferred at turn end, then flush prompts
    /// and queued phone messages once no mode write is blocking them.
    pub(super) fn resume_permission_mode_after_turn(
        &self,
        session_id: SessionId,
        model: SessionModel,
    ) {
        self.inner.with(|i| {
            if let Some(rt) = i.runtime.get_mut(&session_id) {
                rt.permission_retry_on_idle = false;
            }
        });
        self.continue_after_permission_sync(session_id, model);
    }

    /// Continue prompt delivery and queued phone messages when no permission
    /// mode request or retry is blocking the session.
    pub(super) fn continue_after_permission_sync(
        &self,
        session_id: SessionId,
        model: SessionModel,
    ) {
        if self.send_permission_mode_if_needed(session_id) {
            return;
        }
        self.flush_pending_texts(session_id, model);
        self.drain_queued(session_id);
    }

    /// Send prompts queued while the session handshake or a permission-mode
    /// write was still in flight.
    pub(super) fn flush_pending_texts(&self, session_id: SessionId, model: SessionModel) {
        let blocked = self.inner.with(|i| {
            i.runtime.get(&session_id).is_some_and(|rt| {
                rt.pending_permission_request.is_some() || rt.permission_retry_on_idle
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

    /// Send a user message with attachments to a session.
    pub fn send_message_with_attachments(
        &self,
        session_id: SessionId,
        text: &str,
        attachments: Vec<Attachment>,
    ) -> bool {
        let text = text.trim();
        if text.is_empty() && attachments.is_empty() {
            return false;
        }
        let Some(model) = self.session_model(session_id) else {
            return false;
        };
        let meta = model.meta.get_untracked();
        if meta.status != SessionStatus::Idle {
            return false;
        }
        // Convert attachments into the provider-neutral input form, resolving
        // relative paths against the session's workspace and reading image
        // bytes up front.
        let input_attachments: Vec<InputAttachment> = {
            let workspace = self
                .inner
                .with(|i| i.runtime.get(&session_id).map(|rt| rt.cwd.clone()))
                .unwrap_or_default();
            attachments
                .iter()
                .map(|attachment| {
                    let path = attachment
                        .path
                        .as_ref()
                        .or(attachment.preview.as_ref())
                        .map(|path| composer::prompt_path(&workspace, path));
                    let data = if attachment.kind == crate::agent::events::AttachmentKind::Image {
                        attachment.data.clone().or_else(|| {
                            attachment
                                .path
                                .as_ref()
                                .and_then(|path| std::fs::read(path).ok())
                        })
                    } else {
                        attachment.data.clone()
                    };
                    InputAttachment {
                        name: attachment.name.clone(),
                        mime: attachment.mime.clone(),
                        kind: attachment.kind,
                        path,
                        data,
                    }
                })
                .collect()
        };
        let message_attachments: Vec<MessageAttachment> = attachments
            .iter()
            .map(|attachment| MessageAttachment {
                name: attachment.name.clone(),
                mime: attachment.mime.clone(),
                kind: attachment.kind,
                size: attachment.size,
                thumbnail: None,
                preview: attachment.preview_uri(),
            })
            .collect();
        // Record the user message in the reducer and show it immediately.
        let changes = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return None;
            };
            Some(
                rt.reducer
                    .user_message_with_attachments(text, message_attachments),
            )
        });
        if let Some(changes) = changes {
            self.apply_changes(model, changes);
        }
        model
            .meta
            .update(|meta| meta.updated_at = now_unix_millis());
        if model
            .meta
            .with_untracked(|meta| meta.title_source == TitleSource::Default)
        {
            let title = if !text.is_empty() {
                seed_title(text, TITLE_MAX_CHARS)
                    .or_else(|| {
                        let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
                        Some(truncate_chars(line, TITLE_MAX_CHARS))
                    })
                    .or_else(|| {
                        attachments
                            .first()
                            .and_then(|attachment| seed_title(&attachment.name, TITLE_MAX_CHARS))
                    })
            } else {
                attachments
                    .first()
                    .and_then(|attachment| seed_title(&attachment.name, TITLE_MAX_CHARS))
                    .or_else(|| {
                        attachments
                            .first()
                            .map(|attachment| truncate_chars(&attachment.name, TITLE_MAX_CHARS))
                    })
            }
            .unwrap_or_else(|| tr("New Session", "新建会话").to_owned());
            model.meta.update(|m| {
                m.title = title;
                m.title_source = TitleSource::Auto;
                m.title_stage = TitleStage::Seed;
            });
        }
        // Start a process if none is running (passing --resume for restored sessions).
        let started = self.ensure_process(session_id);
        if !started {
            return true;
        }
        let effort_choice = self.effective_effort(model);
        let sent = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return false;
            };
            let Some(process) = rt.process.clone() else {
                return false;
            };
            let stored_id = rt
                .reducer
                .session_id()
                .map(str::to_owned)
                .or_else(|| rt.model.meta.get_untracked().session_id);
            let model_choice = rt.model.meta.get_untracked().model;
            let permission_blocked = rt.provider.defers_permission_mode_until_session()
                && (rt.pending_permission_request.is_some() || rt.permission_retry_on_idle);
            if (rt.provider.defers_prompt_until_session_ready() && !rt.session_ready)
                || permission_blocked
            {
                rt.pending_texts.push(PendingPrompt {
                    text: text.to_owned(),
                    attachments: input_attachments,
                });
            } else {
                match rt.provider.user_message_line_with_attachments(
                    text,
                    &input_attachments,
                    stored_id.as_deref(),
                    model_choice.as_ref(),
                    effort_choice.as_deref(),
                ) {
                    Some(line) => process.send_line(line),
                    // Not ready yet (no session id): queue and send once known.
                    None => rt.pending_texts.push(PendingPrompt {
                        text: text.to_owned(),
                        attachments: input_attachments,
                    }),
                }
            }
            true
        });
        if sent {
            self.inner.with(|i| {
                if let Some(rt) = i.runtime.get_mut(&session_id) {
                    rt.turn_metrics = TurnMetrics::default();
                    rt.turn_started_at = Some(Instant::now());
                }
            });
            model.stats.update(|stats| {
                stats.live_output_tokens = None;
                stats.live_active_ms = None;
                stats.live_speed_tps = None;
            });
            model.meta.update(|m| {
                m.status = SessionStatus::Running;
                m.started = true;
                m.draft = false;
            });
            model.attention.set(false);
        }
        self.save_state();
        sent
    }

    /// Make sure the session has a live process; otherwise spawn one with the cwd and Claude session id.
    fn ensure_process(&self, session_id: SessionId) -> bool {
        enum Action {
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
        let action = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return Action::Missing;
            };
            let desired_effort = if rt.provider.effort_in_launch_args() {
                rt.model.effort.get_untracked().selected.clone()
            } else {
                None
            };
            let desired_permission_mode = rt
                .model
                .meta
                .get_untracked()
                .permission_mode;
            if rt.process.is_some() {
                let effort_changed = rt.provider.effort_in_launch_args()
                    && rt.spawned_effort != desired_effort;
                let permission_mode_changed = rt.provider.permission_mode_at_start()
                    && rt.spawned_permission_mode != Some(desired_permission_mode);
                if effort_changed || permission_mode_changed {
                    // The launch-arg/handshake provider (Claude, Codex) needs a
                    // fresh process to carry the new effort or permission mode;
                    // the next spawn resumes its session.
                    rt.process = None;
                    rt.session_ready = false;
                    rt.spawned_effort = None;
                    rt.spawned_permission_mode = None;
                } else {
                    return Action::Ready;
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
            Action::Spawn {
                cwd: rt.cwd.clone(),
                resume,
                generation,
                provider: rt.provider,
                launch_effort: desired_effort,
                launch_permission_mode: desired_permission_mode,
            }
        });
        let (cwd, resume, generation, prov, launch_effort, launch_permission_mode) = match action {
            Action::Ready => return true,
            Action::Missing => return false,
            Action::Spawn {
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
        let resolved = provider::resolve_launch(
            prov,
            &launch,
            detect::detected_path(prov.kind())
                .map(|path| path.to_string_lossy().into_owned()),
            resume.as_deref(),
            launch_effort.as_deref(),
            launch_permission_mode,
        );
        let adapter = prov.adapter_for(resume.as_deref(), &launch);
        let (handle, events) = spawn_process(
            resolved.program,
            resolved.args,
            resolved.env,
            cwd.clone(),
            adapter,
        );
        for line in prov.initial_lines_for(
            &cwd,
            resume.as_deref(),
            model_choice.as_ref(),
            launch_permission_mode,
            &launch,
        ) {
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
            if let Some(model) = pending {
                if let Some(line) = prov.set_model_line(resume.as_deref(), &model) {
                    handle.send_line(line);
                }
            }
        }
        // A live effort command that does not need a session id (Pi) can be
        // sent right after startup; ACP waits for SessionStarted.
        if !prov.effort_in_launch_args() && !prov.defers_effort_until_session() {
            let selected = self.inner.with(|i| {
                let state = i
                    .runtime
                    .get(&session_id)?
                    .model
                    .effort
                    .get_untracked();
                state.selected.map(|effort| (effort, state.config_id))
            });
            if let Some((effort, config_id)) = selected {
                if let Some(line) =
                    prov.set_reasoning_effort_line(resume.as_deref(), config_id.as_deref(), &effort)
                {
                    handle.send_line(line);
                }
            }
        }
        let stored = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return false;
            };
            rt.process = Some(handle);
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
                    if let Some(line) = rt.provider.permission_line(
                        &pending.request_id,
                        pending.raw_id.as_ref(),
                        &pending.input,
                        &pending.options,
                        false,
                        false,
                        "The user stopped this turn.",
                    ) {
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
            Some(rt.reducer.stop())
        });
        if let Some(changes) = changes {
            self.apply_changes(model, changes);
        }
        model.permission.set(None);
        self.clear_live_speed(session_id, model);
    }

    /// The user made a choice for a permission request.
    pub fn respond_permission(&self, session_id: SessionId, decision: PermissionDecision) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let Some(pending) = model.permission.get_untracked() else {
            return;
        };
        let allow = !matches!(decision, PermissionDecision::Deny);
        let always = decision == PermissionDecision::AllowAlways;
        let changes = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return Vec::new();
            };
            if always {
                rt.allowed_tools.insert(pending.tool_name.clone());
            }
            if let Some(process) = &rt.process {
                let line = rt.provider.permission_line(
                    &pending.request_id,
                    pending.raw_id.as_ref(),
                    &pending.input,
                    &pending.options,
                    allow,
                    always,
                    "The user declined this action.",
                );
                if let Some(line) = line {
                    process.send_line(line);
                }
            }
            rt.reducer.permission_decision(&pending.request_id, allow)
        });
        self.apply_changes(model, changes);
        model.permission.set(None);
        model.meta.update(|m| {
            if m.status == SessionStatus::WaitingPermission {
                m.status = SessionStatus::Running;
            }
        });
    }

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
            rt.permission_config_id = None;
            rt.agent_permission_modes.clear();
            rt.permission_capability_known = false;
            rt.reported_permission_mode = None;
            rt.pending_permission_request = None;
            rt.pending_permission_report = None;
            rt.permission_retry_on_idle = false;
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

    /// Choose a permission mode for a session. Switching to Full access asks
    /// for confirmation first; switching back to Ask applies immediately.
    pub fn request_session_permission_mode(&self, session_id: SessionId, mode: PermissionMode) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let meta = model.meta.get_untracked();
        if !model.permission_modes.with_untracked(|modes| modes.contains(&mode))
            || meta.permission_mode == mode
        {
            return;
        }
        if mode != PermissionMode::FullAccess {
            self.set_session_permission_mode(session_id, mode);
            return;
        }
        let store = *self;
        self.owner.run(|| {
            spawn(async move {
                let answer = nsh_core::element::dialog(AlertDialogRequest {
                    id: 0,
                    title: Some(tr("Enable Full access?", "开启完全访问？")),
                    message: Some(tr(
                        "Full access lets the agent run tools and change files without asking for approval. Only use it for trusted tasks.",
                        "完全访问将允许智能体直接运行工具和修改文件，不再弹出审批。请仅在信任的任务中开启。",
                    )),
                    buttons: vec![
                        DialogButton {
                            text: tr("Cancel", "取消"),
                            style: DialogButtonStyle::Cancel,
                        },
                        DialogButton {
                            text: tr("Enable Full access", "开启完全访问"),
                            style: DialogButtonStyle::Destructive,
                        },
                    ],
                    cancelable: true,
                    sheet: false,
                    input: None,
                })
                .await;
                if answer.index == 1 {
                    store.set_session_permission_mode(session_id, PermissionMode::FullAccess);
                }
            });
        });
    }

    /// Apply a supported permission mode to a session. Providers that bake the
    /// mode into their process start (Claude, Codex) pick it up on the next
    /// spawn; ACP providers enforce Full access by auto-answering requests.
    pub fn set_session_permission_mode(&self, session_id: SessionId, mode: PermissionMode) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let meta = model.meta.get_untracked();
        if !model.permission_modes.with_untracked(|modes| modes.contains(&mode))
            || meta.permission_mode == mode
        {
            return;
        }
        model.meta.update(|m| m.permission_mode = mode);
        if mode == PermissionMode::FullAccess && model.permission.get_untracked().is_some() {
            self.respond_permission(session_id, PermissionDecision::AllowOnce);
        }
        self.send_permission_mode_if_needed(session_id);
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
    pub(super) fn sync_effort_state(&self, model: SessionModel) {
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
