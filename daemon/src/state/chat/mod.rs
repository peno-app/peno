//! Session actions: composing and sending messages.

mod process;
mod queue;
mod selection;

use super::helpers::now_unix_millis;
use super::*;

impl Store {
    /// Send what is in the active session's composer draft.
    pub fn send_composer(&self) {
        let _ = self.send_composer_with(SendMode::Auto);
    }

    /// Submit the active session's composer draft with an optional delivery mode.
    pub fn send_composer_with(&self, mode: SendMode) -> SendOutcome {
        let Some(workspace) = self.active_workspace() else {
            return SendOutcome::Rejected {
                reason: "workspace".into(),
            };
        };
        let Some(session) = self.active_session() else {
            self.new_session();
            return SendOutcome::Rejected {
                reason: "session".into(),
            };
        };
        let draft = session.draft.get_untracked();
        if draft.is_empty() {
            return SendOutcome::Rejected {
                reason: "empty".into(),
            };
        }
        let text = draft.text.trim().to_owned();
        let picked_leading = draft
            .picked_skill
            .as_deref()
            .is_some_and(|token| token == composer::leading_token(&text));
        if !picked_leading
            && draft.attachments.is_empty()
            && let Some((name, _args)) = composer::parse_leading_slash(&text)
            && self.handle_local_command(workspace, session, name)
        {
            session.draft.update(ComposerDraft::clear);
            return SendOutcome::Handled;
        }
        let outcome = self.submit_draft(session, &draft, mode);
        if outcome.consumed() {
            session.draft.update(ComposerDraft::clear);
        }
        outcome
    }

    /// Handle a local slash command typed in the composer. Returns whether the
    /// text was consumed as a local command.
    pub(crate) fn handle_local_command(
        &self,
        workspace: WorkspaceModel,
        session: SessionModel,
        name: &str,
    ) -> bool {
        let Some(command) = composer::local_command(name) else {
            return false;
        };
        match command.name {
            "help" => {
                let provider = session.meta.get_untracked().provider;
                let reported = session.slash_commands.get_untracked();
                let scanned = self
                    .active_workspace()
                    .map(|workspace| self.agent_skills(workspace, provider))
                    .unwrap_or_default();
                let catalog = skills::build_catalog(provider, &reported, &scanned);
                let mut lines = vec![tr("Available commands:", "可用命令：")];
                for command in composer::LOCAL_COMMANDS {
                    lines.push(format!("/{} — {}", command.name, command.description()));
                }
                for command in &catalog.commands {
                    let description = if command.description.is_empty() {
                        tr("Agent command", "智能体命令")
                    } else {
                        command.description.clone()
                    };
                    lines.push(format!("/{} — {description}", command.name));
                }
                if !catalog.skills.is_empty() {
                    lines.push(tr("Skills:", "技能："));
                    for skill in &catalog.skills {
                        let description = if skill.description.is_empty() {
                            tr("Skill", "技能")
                        } else {
                            skill.description.clone()
                        };
                        lines.push(format!(
                            "{} — {description}",
                            skills::skill_token(provider, &skill.name)
                        ));
                    }
                }
                lines.push(tr(
                    "Type @ to mention a workspace file.",
                    "输入 @ 可引用工作区文件。",
                ));
                self.push_notice(session.id, session, lines.join("\n"), NoticeTone::Info);
            }
            "context" => {
                let meta = session.meta.get_untracked();
                let message = match (meta.context_tokens, meta.context_window) {
                    (Some(tokens), Some(window)) if window > 0 => {
                        let pct = ((tokens as f64 / window as f64) * 100.0).round() as u64;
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
                self.push_notice(session.id, session, message, NoticeTone::Info);
            }
            "clear" => {
                if workspace.bot_owner.is_some() {
                    self.push_notice(
                        session.id,
                        session,
                        tr("Bots keep one Home chat.", "Bot 只有一个主会话。").to_owned(),
                        NoticeTone::Info,
                    );
                    return true;
                }
                let selection = self.new_session_selection(Some(workspace));
                let entry = self.new_session_in(workspace, selection);
                workspace.active.set(Some(entry.id));
                self.save_state();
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
        true
    }

    /// Whether a bot session cannot take turns right now (disabled or missing workspace).
    pub(crate) fn bot_turns_blocked(&self, model: &SessionModel) -> bool {
        let Some(bot_id) = model.meta.with_untracked(|meta| meta.bot_id) else {
            return false;
        };
        match self.bot(bot_id) {
            Some(bot) => !bot.enabled || !bot.workspace_available(),
            None => true,
        }
    }

    /// Send a user message to a session. Returns whether it was sent.
    pub fn send_message(&self, session_id: SessionId, text: &str) -> bool {
        self.send_message_with_attachments(session_id, text, Vec::new())
    }

    /// Convert composer attachments into provider input and timeline metadata.
    pub(crate) fn resolve_attachments(
        &self,
        session_id: SessionId,
        attachments: &[Attachment],
    ) -> (Vec<InputAttachment>, Vec<MessageAttachment>) {
        let workspace = self
            .inner
            .with(|i| i.runtime.get(&session_id).map(|rt| rt.cwd.clone()))
            .unwrap_or_default();
        let input_attachments: Vec<InputAttachment> = attachments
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
            .collect();
        let message_attachments = attachments.iter().map(Attachment::metadata).collect();
        (input_attachments, message_attachments)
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
        let provider_text = match meta.bot_id {
            Some(bot_id) => {
                let Some(bot) = self.bot(bot_id) else {
                    return false;
                };
                if !bot.enabled {
                    self.push_notice(
                        session_id,
                        model,
                        tr(
                            "This bot is turned off. Turn it on in Bot settings.",
                            "该 Bot 已停用，请在 Bot 设置中启用。",
                        )
                        .to_owned(),
                        crate::agent::reducer::NoticeTone::Info,
                    );
                    return false;
                }
                if !bot.workspace_available() {
                    self.push_notice(
                        session_id,
                        model,
                        tr(
                            "The workspace bound to this bot is unavailable. Pick another workspace in Bot settings.",
                            "该 Bot 绑定的工作区不可用，请在 Bot 设置中选择其他工作区。",
                        )
                        .to_owned(),
                        crate::agent::reducer::NoticeTone::Info,
                    );
                    return false;
                }
                self.bot_provider_text(bot_id, text)
            }
            None => text.to_owned(),
        };
        // Convert attachments into the provider-neutral input form, resolving
        // relative paths against the session's workspace and reading image
        // bytes up front.
        let (input_attachments, message_attachments) =
            self.resolve_attachments(session_id, &attachments);
        // A model switched since the last message gets a divider above this one.
        let hash = super::model_log::text_hash(text);
        let nth = model.items.with_untracked(|slots| {
            slots
                .iter()
                .filter(|slot| {
                    slot.data.with_untracked(|data| {
                        matches!(data, ItemData::User { text, .. }
                            if super::model_log::text_hash(text) == hash)
                    })
                })
                .count()
        });
        let mut divider = None;
        model.meta.update(|meta| {
            divider =
                meta.model_log
                    .take_divider(meta.model.as_ref(), text, nth, now_unix_millis());
        });
        // Record the user message in the reducer and show it immediately.
        let changes = self.inner.with(|i| {
            let reducer = &mut i.runtime.get_mut(&session_id)?.reducer;
            let mut changes: Vec<Change> = divider
                .map(|divider| Change::Append(reducer.model_switch_item(divider.from, divider.to)))
                .into_iter()
                .collect();
            changes.extend(reducer.user_message_with_attachments(text, message_attachments));
            Some(changes)
        });
        if let Some(changes) = changes {
            self.apply_changes(model, changes);
        }
        model
            .meta
            .update(|meta| meta.updated_at = now_unix_millis());
        model.queue_paused.set(false);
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
            let permission_blocked =
                rt.pending_permission_request.is_some() || rt.permission_retry_on_idle;
            let model_switch_blocked =
                rt.provider.reports_model_switch() && !rt.model_switches.is_empty();
            if (rt.provider.defers_prompt_until_session_ready() && !rt.session_ready)
                || permission_blocked
                || model_switch_blocked
            {
                rt.pending_texts.push(PendingPrompt {
                    text: provider_text.clone(),
                    attachments: input_attachments,
                });
            } else {
                match rt.provider.user_message_line_with_attachments(
                    &provider_text,
                    &input_attachments,
                    stored_id.as_deref(),
                    model_choice.as_ref(),
                    effort_choice.as_deref(),
                ) {
                    Some(line) => process.send_line(line),
                    // Not ready yet (no session id): queue and send once known.
                    None => rt.pending_texts.push(PendingPrompt {
                        text: provider_text.clone(),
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
}
