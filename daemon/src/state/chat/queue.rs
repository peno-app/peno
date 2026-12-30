//! Prompt queueing, stop-pause/resume, and composer submission.

use super::super::helpers::now_unix_millis;
use super::super::*;
use crate::agent::provider::SteerMode;
use std::time::Duration;

pub(crate) const MAX_QUEUED_PROMPTS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EnqueueError {
    Missing,
    Blocked,
    QueueFull,
}

impl Store {
    fn next_queued_id(&self) -> u64 {
        self.inner.with(|i| {
            let id = i.next_queued_id;
            i.next_queued_id += 1;
            id
        })
    }

    /// Queue a prompt (text and/or attachments) for the next idle turn.
    pub(crate) fn enqueue_prompt(
        &self,
        session_id: SessionId,
        text: &str,
        attachments: Vec<Attachment>,
    ) -> Result<u64, EnqueueError> {
        let text = text.trim();
        if text.is_empty() && attachments.is_empty() {
            return Err(EnqueueError::Missing);
        }
        let Some(model) = self.session_model(session_id) else {
            return Err(EnqueueError::Missing);
        };
        if self.bot_turns_blocked(&model) {
            return Err(EnqueueError::Blocked);
        }
        let id = self.next_queued_id();
        let prompt = QueuedPrompt {
            id,
            text: text.to_owned(),
            attachments,
        };
        let mut queued = false;
        model.queue.update(|queue| {
            if queue.len() < MAX_QUEUED_PROMPTS {
                queue.push(prompt.clone());
                queued = true;
            }
        });
        if !queued {
            return Err(EnqueueError::QueueFull);
        }
        model.queue_paused.set(false);
        model
            .meta
            .update(|meta| meta.updated_at = now_unix_millis());
        Ok(id)
    }

    /// Queue a phone prompt to be sent when the active turn finishes.
    pub fn queue_message(&self, session_id: SessionId, text: &str) -> bool {
        self.enqueue_prompt(session_id, text, Vec::new()).is_ok()
    }

    /// Remove one queued entry and return its full draft for editing.
    pub fn withdraw_queued(&self, session_id: SessionId, id: u64) -> Option<QueuedDraft> {
        let model = self.session_model(session_id)?;
        let mut draft = None;
        model.queue.update(|queue| {
            if let Some(index) = queue.iter().position(|item| item.id == id) {
                let item = queue.remove(index);
                draft = Some(QueuedDraft {
                    text: item.text,
                    attachments: item.attachments,
                });
            }
        });
        if draft.is_some() {
            self.reset_pause_when_empty(model);
        }
        draft
    }

    /// Delete one queued entry.
    pub fn remove_queued(&self, session_id: SessionId, id: u64) -> bool {
        let Some(model) = self.session_model(session_id) else {
            return false;
        };
        let mut removed = false;
        model.queue.update(|queue| {
            let before = queue.len();
            queue.retain(|item| item.id != id);
            removed = queue.len() != before;
        });
        if removed {
            self.reset_pause_when_empty(model);
        }
        removed
    }

    fn reset_pause_when_empty(&self, model: SessionModel) {
        if model.queue.with_untracked(Vec::is_empty) {
            model.queue_paused.set(false);
        }
    }

    fn remove_queue_entry(&self, model: SessionModel, id: u64) {
        model
            .queue
            .update(|queue| queue.retain(|item| item.id != id));
        self.reset_pause_when_empty(model);
    }

    /// Send or steer one queued entry now. Returns `None` for an unknown id.
    pub fn promote_queued(&self, session_id: SessionId, id: u64) -> Option<SendOutcome> {
        let model = self.session_model(session_id)?;
        let (index, item) = model.queue.with_untracked(|queue| {
            queue
                .iter()
                .position(|item| item.id == id)
                .map(|index| (index, queue[index].clone()))
        })?;
        if model.meta.get_untracked().status == SessionStatus::Idle {
            model
                .queue
                .update(|queue| queue.retain(|entry| entry.id != id));
            model.queue_paused.set(false);
            let sent = self.send_message_with_attachments(
                session_id,
                &item.text,
                item.attachments.clone(),
            );
            if sent {
                return Some(SendOutcome::Sent);
            }
            model.queue.update(|queue| {
                let index = index.min(queue.len());
                queue.insert(index, item);
            });
            return Some(SendOutcome::Rejected {
                reason: "not_sent".into(),
            });
        }
        match self.try_steer(model, &item.text, item.attachments.clone(), false, Some(id)) {
            Ok(()) => Some(SendOutcome::Steered),
            Err(reason) => Some(SendOutcome::QueuedFallback { id, reason }),
        }
    }

    /// Clear the pause left by Stop; an idle session sends the head immediately.
    pub fn resume_queue(&self, session_id: SessionId) -> bool {
        let Some(model) = self.session_model(session_id) else {
            return false;
        };
        let had_queue = model.queue.with_untracked(|queue| !queue.is_empty());
        model.queue_paused.set(false);
        if model.meta.get_untracked().status == SessionStatus::Idle {
            self.drain_queued(session_id);
        }
        had_queue
    }

    /// Send the next queued prompt after a turn settles.
    pub(in crate::state) fn drain_queued(&self, session_id: SessionId) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        if model.queue_paused.get_untracked() {
            return;
        }
        if self.steer_pending(session_id) {
            return;
        }
        let next = model.queue.with_untracked(|queue| queue.first().cloned());
        let Some(item) = next else {
            return;
        };
        model
            .queue
            .update(|queue| queue.retain(|entry| entry.id != item.id));
        if !self.send_message_with_attachments(session_id, &item.text, item.attachments.clone()) {
            if self.bot_turns_blocked(&model) {
                model.queue.set(Vec::new());
                model.queue_paused.set(false);
            } else {
                model.queue.update(|queue| queue.insert(0, item));
            }
            return;
        }
        self.reset_pause_when_empty(model);
    }

    pub(super) fn steer_pending(&self, session_id: SessionId) -> bool {
        self.inner.with(|i| {
            i.runtime
                .get(&session_id)
                .is_some_and(|rt| rt.pending_steer.is_some())
        })
    }

    fn steer_interrupt_pending(&self, session_id: SessionId) -> bool {
        self.inner.with(|i| {
            i.runtime
                .get(&session_id)
                .is_some_and(|rt| rt.steer_interrupt_pending)
        })
    }

    /// Whether the session can accept a message injected into the running turn.
    pub(crate) fn can_steer_session(&self, model: &SessionModel) -> bool {
        let meta = model.meta.get_untracked();
        if meta.status != SessionStatus::Running {
            return false;
        }
        if provider::provider(meta.provider).steer_mode() == provider::SteerMode::Unsupported {
            return false;
        }
        self.inner.with(|i| {
            i.runtime.get(&model.id).is_some_and(|rt| {
                !rt.steer_disabled
                    && !rt.steer_interrupt_pending
                    && rt.pending_steer.is_none()
                    && rt.process.is_some()
                    && rt.session_ready
                    && rt.pending_permission_request.is_none()
                    && !rt.permission_retry_on_idle
                    && !(rt.provider.reports_model_switch() && !rt.model_switches.is_empty())
                    && rt.pending_question.is_none()
            })
        })
    }

    /// Queue id currently waiting for a steer acknowledgement, if any.
    pub(crate) fn steering_id(&self, session_id: SessionId) -> Option<u64> {
        self.inner.with(|i| {
            i.runtime
                .get(&session_id)
                .and_then(|rt| rt.pending_steer.as_ref().and_then(|steer| steer.queue_id))
        })
    }

    fn steer_fallback_reason(
        &self,
        session: SessionModel,
        text: &str,
        picked_skill: bool,
    ) -> Option<FallbackReason> {
        let meta = session.meta.get_untracked();
        if composer::parse_leading_slash(text).is_some() || picked_skill {
            return Some(FallbackReason::SlashCommand);
        }
        if meta.status == SessionStatus::WaitingPermission {
            return Some(FallbackReason::WaitingPermission);
        }
        if self.steer_pending(session.id) || self.steer_interrupt_pending(session.id) {
            return Some(FallbackReason::SteerPending);
        }
        if provider::provider(meta.provider).steer_mode() == SteerMode::Unsupported
            || !self.can_steer_session(&session)
        {
            return Some(FallbackReason::SteerUnsupported);
        }
        None
    }

    fn try_steer(
        &self,
        session: SessionModel,
        text: &str,
        attachments: Vec<Attachment>,
        picked_skill: bool,
        queue_id: Option<u64>,
    ) -> Result<(), FallbackReason> {
        if let Some(reason) = self.steer_fallback_reason(session, text, picked_skill) {
            return Err(reason);
        }
        let meta = session.meta.get_untracked();
        let provider_text = match meta.bot_id {
            Some(bot_id) => {
                let Some(bot) = self.bot(bot_id) else {
                    return Err(FallbackReason::SteerUnsupported);
                };
                if !bot.enabled || !bot.workspace_available() {
                    return Err(FallbackReason::SteerUnsupported);
                }
                self.bot_provider_text(bot_id, text)
            }
            None => text.to_owned(),
        };
        let (input_attachments, message_attachments) =
            self.resolve_attachments(session.id, &attachments);
        let effort_choice = self.effective_effort(session);
        let prepared = self.inner.with(|i| {
            let rt = i.runtime.get_mut(&session.id)?;
            let mode = rt.provider.steer_mode();
            if mode == SteerMode::Unsupported
                || rt.steer_disabled
                || rt.steer_interrupt_pending
                || rt.pending_steer.is_some()
                || rt.pending_permission_request.is_some()
                || rt.permission_retry_on_idle
                || (rt.provider.reports_model_switch() && !rt.model_switches.is_empty())
                || rt.pending_question.is_some()
            {
                return None;
            }
            let process = rt.process.clone()?;
            let stored_id = rt
                .reducer
                .session_id()
                .map(str::to_owned)
                .or_else(|| rt.model.meta.get_untracked().session_id);
            let model_choice = rt.model.meta.get_untracked().model;
            let turn_id = rt.current_turn_id.clone();
            let line = rt.provider.steer_line_with_attachments(
                &provider_text,
                &input_attachments,
                stored_id.as_deref(),
                turn_id.as_deref(),
                model_choice.as_ref(),
                effort_choice.as_deref(),
            )?;
            let generation = rt.generation;
            Some((process, line, mode, generation))
        });
        let Some((process, line, mode, generation)) = prepared else {
            return Err(FallbackReason::SteerUnsupported);
        };
        session.queue_paused.set(false);
        match mode {
            SteerMode::FireAndForget => {
                self.inner.with(|i| {
                    if let Some(rt) = i.runtime.get_mut(&session.id) {
                        rt.steer_interrupt_pending = true;
                    }
                });
                if let Some(id) = queue_id {
                    self.remove_queue_entry(session, id);
                }
                process.send_line(line);
                self.record_steered_message(session, text, message_attachments);
                Ok(())
            }
            SteerMode::Acknowledged => {
                self.inner.with(|i| {
                    if let Some(rt) = i.runtime.get_mut(&session.id) {
                        rt.pending_steer = Some(PendingSteer {
                            text: text.to_owned(),
                            attachments,
                            message_attachments,
                            queue_id,
                            generation,
                            settled: false,
                        });
                    }
                });
                process.send_line(line);
                let store = *self;
                let session_id = session.id;
                set_timeout(Duration::from_secs(5), move || {
                    store.pending_steer_timeout(session_id, generation);
                });
                Ok(())
            }
            SteerMode::Unsupported => Err(FallbackReason::SteerUnsupported),
        }
    }

    fn record_steered_message(
        &self,
        model: SessionModel,
        text: &str,
        message_attachments: Vec<MessageAttachment>,
    ) {
        let changes = self.inner.with(|i| {
            i.runtime.get_mut(&model.id).map(|rt| {
                rt.reducer
                    .steer_message_with_attachments(text, message_attachments)
            })
        });
        if let Some(changes) = changes {
            self.apply_changes(model, changes);
        }
        model.meta.update(|m| m.updated_at = now_unix_millis());
        model.attention.set(false);
    }

    fn pending_steer_timeout(&self, session_id: SessionId, generation: u64) {
        let matches = self.inner.with(|i| {
            i.runtime.get(&session_id).is_some_and(|rt| {
                rt.generation == generation
                    && rt
                        .pending_steer
                        .as_ref()
                        .is_some_and(|steer| !steer.settled && steer.generation == generation)
            })
        });
        if !matches {
            return;
        }
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        self.handle_steer_settled(session_id, model, false, None);
    }

    /// Apply a provider's steer acknowledgement (or timeout/refusal).
    pub(in crate::state) fn handle_steer_settled(
        &self,
        session_id: SessionId,
        model: SessionModel,
        accepted: bool,
        error: Option<String>,
    ) {
        let pending = self.inner.with(|i| {
            let rt = i.runtime.get_mut(&session_id)?;
            let current = rt.pending_steer.as_ref()?;
            if current.settled || current.generation != rt.generation {
                return None;
            }
            let mut taken = rt.pending_steer.take()?;
            taken.settled = true;
            Some(taken)
        });
        let Some(pending) = pending else {
            return;
        };
        if accepted {
            if let Some(id) = pending.queue_id {
                self.remove_queue_entry(model, id);
            }
            self.record_steered_message(model, &pending.text, pending.message_attachments);
            if model.meta.get_untracked().status == SessionStatus::Idle {
                self.drain_queued(session_id);
            }
            return;
        }
        let lower = error.as_deref().unwrap_or("").to_ascii_lowercase();
        let unsupported = lower.contains("unknown command")
            || lower.contains("not supported")
            || lower.contains("unsupported");
        if unsupported {
            self.inner.with(|i| {
                if let Some(rt) = i.runtime.get_mut(&session_id) {
                    rt.steer_disabled = true;
                }
            });
        }
        if pending.queue_id.is_none() {
            let was_paused = model.queue_paused.get_untracked();
            match self.enqueue_prompt(session_id, &pending.text, pending.attachments) {
                Ok(_) => {
                    if was_paused {
                        model.queue_paused.set(true);
                    }
                }
                Err(_) => {
                    self.push_notice(
                        session_id,
                        model,
                        tr(
                            "Couldn't queue the message: the queue is full.",
                            "无法加入排队：队列已满。",
                        )
                        .to_owned(),
                        NoticeTone::Warning,
                    );
                }
            }
        }
        let notice = if unsupported {
            tr(
                "This agent can't take mid-turn messages; the message was queued for the next turn.",
                "当前智能体不支持中途插入，消息已改为排队。",
            )
        } else {
            tr(
                "Steering wasn't accepted; the message was queued for the next turn.",
                "中途插入未被接受，消息已改为排队。",
            )
        };
        self.push_notice(session_id, model, notice.to_owned(), NoticeTone::Warning);
        if model.meta.get_untracked().status == SessionStatus::Idle
            && !model.queue_paused.get_untracked()
        {
            self.drain_queued(session_id);
        }
    }

    fn queue_fallback(
        &self,
        session: SessionModel,
        text: &str,
        attachments: Vec<Attachment>,
        reason: FallbackReason,
    ) -> SendOutcome {
        match self.enqueue_prompt(session.id, text, attachments) {
            Ok(id) => SendOutcome::QueuedFallback { id, reason },
            Err(EnqueueError::QueueFull) => SendOutcome::QueueFull,
            Err(EnqueueError::Blocked | EnqueueError::Missing) => SendOutcome::Rejected {
                reason: "blocked".into(),
            },
        }
    }

    /// Deliver a composer draft, queueing or steering while a turn is running.
    pub(in crate::state) fn submit_draft(
        &self,
        session: SessionModel,
        draft: &ComposerDraft,
        mode: SendMode,
    ) -> SendOutcome {
        let text = draft.text.trim().to_owned();
        let attachments = draft.attachments.clone();
        if text.is_empty() && attachments.is_empty() {
            return SendOutcome::Rejected {
                reason: "empty".into(),
            };
        }
        if session.meta.get_untracked().status == SessionStatus::Idle {
            return if self.send_message_with_attachments(session.id, &text, attachments) {
                session.queue_paused.set(false);
                SendOutcome::Sent
            } else {
                SendOutcome::Rejected {
                    reason: "not_sent".into(),
                }
            };
        }
        let want_steer = match mode {
            SendMode::Steer => true,
            SendMode::Queue => false,
            SendMode::Auto => {
                self.follow_up_behavior_signal().get_untracked() == FollowUpBehavior::Steer
            }
        };
        if want_steer {
            if let Some(reason) =
                self.steer_fallback_reason(session, &text, draft.picked_skill.is_some())
            {
                return self.queue_fallback(session, &text, attachments, reason);
            }
            return match self.try_steer(
                session,
                &text,
                attachments.clone(),
                draft.picked_skill.is_some(),
                None,
            ) {
                Ok(()) => SendOutcome::Steered,
                Err(reason) => self.queue_fallback(session, &text, attachments, reason),
            };
        }
        match self.enqueue_prompt(session.id, &text, attachments) {
            Ok(id) => SendOutcome::Queued { id },
            Err(EnqueueError::QueueFull) => SendOutcome::QueueFull,
            Err(EnqueueError::Blocked | EnqueueError::Missing) => SendOutcome::Rejected {
                reason: "blocked".into(),
            },
        }
    }
}
