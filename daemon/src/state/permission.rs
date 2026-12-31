//! Permission-mode synchronization and tool-approval transactions.
//!
//! Owns the permission state machine spread across `SessionRuntime`:
//! auto-approval of tool requests, agent-reported mode changes, in-flight
//! mode switches and fallbacks, and the user-facing mode actions.

use super::store::PendingQuestion;
use super::*;
use serde_json::Value;

/// Outcome of an agent accepting an in-flight permission-mode switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SwitchSucceeded {
    Ignore,
    Applied {
        requested: PermissionMode,
    },
    Downgraded {
        requested: PermissionMode,
        reported: PermissionMode,
    },
}

/// ACP agents that multiplex multiple-choice questions through
/// `session/request_permission` (Command Code's `ask_user_question`) offer
/// only `allow_once` options; normal approvals always include reject options.
fn is_choice_prompt(options: &[crate::agent::events::PermissionOption]) -> bool {
    !options.is_empty() && options.iter().all(|option| option.kind == "allow_once")
}

fn is_reject_option(option: &crate::agent::events::PermissionOption) -> bool {
    option.kind.starts_with("reject") || option.kind == "deny"
}

fn switch_succeeded(
    pending: Option<&(String, PermissionMode)>,
    report: Option<PermissionMode>,
    request_id: &str,
) -> SwitchSucceeded {
    let Some((pending_id, requested)) = pending else {
        return SwitchSucceeded::Ignore;
    };
    if pending_id != request_id {
        return SwitchSucceeded::Ignore;
    }
    match report {
        Some(reported) if reported != *requested => SwitchSucceeded::Downgraded {
            requested: *requested,
            reported,
        },
        _ => SwitchSucceeded::Applied {
            requested: *requested,
        },
    }
}

/// Outcome of an agent rejecting an in-flight permission-mode switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SwitchFailed {
    /// No matching in-flight request; runtime state stays untouched.
    Ignore,
    /// Matching request cleared; the fallback equals the desired mode.
    Cleared,
    /// A live switch on a launch-arg provider was refused; the desired mode
    /// stays selected and applies on the next process spawn.
    LiveRejected,
    Busy,
    Retry,
    RolledBack {
        fallback: PermissionMode,
    },
}

struct FailedSwitch<'a> {
    pending: Option<(&'a str, PermissionMode)>,
    report: Option<PermissionMode>,
    reported: Option<PermissionMode>,
    desired: PermissionMode,
    busy: bool,
    default_mode: PermissionMode,
    default_supported: bool,
    request_id: &'a str,
}

fn fail_switch(input: FailedSwitch<'_>) -> SwitchFailed {
    let Some((pending_id, requested)) = input.pending else {
        return SwitchFailed::Ignore;
    };
    if pending_id != input.request_id {
        return SwitchFailed::Ignore;
    }
    let reported = input.report.or(input.reported);
    if input.busy {
        return SwitchFailed::Busy;
    }
    if input.desired != requested {
        return SwitchFailed::Retry;
    }
    let fallback = reported.unwrap_or({
        if input.default_supported {
            input.default_mode
        } else {
            PermissionMode::Ask
        }
    });
    if fallback == input.desired {
        SwitchFailed::Cleared
    } else {
        SwitchFailed::RolledBack { fallback }
    }
}

/// A session-scoped permission-mode change suggested by the provider's
/// approval request (Claude `permission_suggestions` `setMode`).
fn suggested_session_mode(
    provider: &dyn provider::Provider,
    suggestions: &[Value],
) -> Option<PermissionMode> {
    suggestions.iter().rev().find_map(|suggestion| {
        if suggestion.get("type").and_then(Value::as_str) != Some("setMode") {
            return None;
        }
        if suggestion.get("destination").and_then(Value::as_str) != Some("session") {
            return None;
        }
        let mode = suggestion.get("mode").and_then(Value::as_str)?;
        provider.permission_mode_from_agent_id(mode)
    })
}

/// Reset permission-mode protocol state when a process ends or switches provider.
pub(super) fn reset_permission_runtime(rt: &mut SessionRuntime) {
    rt.permission_config_id = None;
    rt.agent_permission_modes.clear();
    rt.permission_capability_known = false;
    rt.reported_permission_mode = None;
    rt.pending_permission_request = None;
    rt.pending_permission_report = None;
    rt.permission_retry_on_idle = false;
    rt.pending_question = None;
    rt.steer_interrupt_pending = false;
}

fn async_question_reply(answers: &[(String, serde_json::Value)]) -> String {
    let rendered: Vec<(String, String)> = answers
        .iter()
        .filter_map(|(question, value)| {
            let text = match value {
                serde_json::Value::String(text) if !text.trim().is_empty() => {
                    text.trim().to_owned()
                }
                serde_json::Value::Array(items) => {
                    let values: Vec<&str> = items
                        .iter()
                        .filter_map(serde_json::Value::as_str)
                        .map(str::trim)
                        .filter(|item| !item.is_empty())
                        .collect();
                    if values.is_empty() {
                        return None;
                    }
                    values.join(", ")
                }
                _ => return None,
            };
            Some((question.clone(), text))
        })
        .collect();
    match rendered.as_slice() {
        [(_, answer)] => answer.clone(),
        _ => rendered
            .into_iter()
            .map(|(question, answer)| format!("{question}: {answer}"))
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

impl Store {
    /// Sends a permission-mode switch to a live process when the desired mode
    /// differs from the reported one and the agent supports switching natively.
    /// Returns whether a mode write is still pending (in flight or deferred
    /// until the running turn settles), which holds user prompts.
    pub(super) fn send_permission_mode_if_needed(&self, session_id: SessionId) -> bool {
        let action = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return (None, false);
            };
            let deferring = rt.provider.defers_permission_mode_until_session();
            if deferring {
                if !rt.session_ready {
                    return (None, false);
                }
            } else if !rt.provider.switches_permission_mode_live() {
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
            let current = if deferring {
                rt.reported_permission_mode
            } else {
                if rt.process.is_none() || !rt.session_ready {
                    return (None, false);
                }
                rt.spawned_permission_mode
            };
            if current == Some(desired) {
                return (None, false);
            }
            if deferring && !rt.agent_permission_modes.contains(&desired) {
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
            let Some((request_id, line)) = rt.provider.set_permission_mode_line(
                stored_id.as_deref(),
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

    /// The user made a choice for a permission request or question prompt.
    pub fn respond_permission(&self, session_id: SessionId, decision: PermissionDecision) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let Some(pending) = model.permission.get_untracked() else {
            return;
        };
        if pending.kind == PermissionKind::Question {
            self.respond_question(session_id, model, pending, decision);
            return;
        }
        let allow = !matches!(decision, PermissionDecision::Deny);
        let always = decision == PermissionDecision::AllowAlways;
        let mut synced_mode = None;
        let changes = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return Vec::new();
            };
            if always {
                rt.allowed_tools.insert(pending.tool_name.clone());
                if let Some(mode) =
                    suggested_session_mode(rt.provider, &pending.permission_suggestions)
                {
                    rt.reported_permission_mode = Some(mode);
                    if !rt.provider.defers_permission_mode_until_session() {
                        rt.spawned_permission_mode = Some(mode);
                    }
                    synced_mode = Some(mode);
                }
            }
            if let Some(process) = &rt.process {
                let line = rt.provider.permission_line(&provider::PermissionAnswer {
                    request_id: &pending.request_id,
                    raw_id: pending.raw_id.as_ref(),
                    input: &pending.input,
                    options: &pending.options,
                    allow,
                    always,
                    selected: None,
                    message: "The user declined this action.",
                    permission_suggestions: if always {
                        &pending.permission_suggestions
                    } else {
                        &[]
                    },
                });
                if let Some(line) = line {
                    process.send_line(line);
                }
            }
            rt.reducer.permission_decision(&pending.request_id, allow)
        });
        self.apply_changes(model, changes);
        if let Some(mode) = synced_mode {
            model.meta.update(|m| m.permission_mode = mode);
            self.record_session_selection(session_id);
            self.save_state();
        }
        model.permission.set(None);
        model.meta.update(|m| {
            if m.status == SessionStatus::WaitingPermission {
                m.status = SessionStatus::Running;
            }
        });
    }

    /// Answer a question prompt, advancing to the next question of a batch or
    /// replying to the provider once every question is answered.
    fn respond_question(
        &self,
        session_id: SessionId,
        model: SessionModel,
        pending: PendingPermission,
        decision: PermissionDecision,
    ) {
        let cancelled = matches!(decision, PermissionDecision::Deny);
        let mut selected: Vec<String> = match &decision {
            PermissionDecision::Select(values) => values.clone(),
            PermissionDecision::AllowOnce | PermissionDecision::AllowAlways => pending
                .options
                .first()
                .map(|option| option.option_id.clone())
                .into_iter()
                .collect(),
            PermissionDecision::Deny => Vec::new(),
        };
        if !pending.multi_select {
            selected.truncate(1);
        }
        if !cancelled && selected.is_empty() {
            return;
        }
        let mut next_pending: Option<PendingPermission> = None;
        let mut done = false;
        let mut async_reply: Option<String> = None;
        let changes = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return Vec::new();
            };
            let provider = rt.provider;
            let process = rt.process.clone();
            let thread_id = rt
                .reducer
                .session_id()
                .map(str::to_owned)
                .or_else(|| rt.model.meta.get_untracked().session_id);
            let via_permission = rt
                .pending_question
                .as_ref()
                .is_some_and(|batch| batch.via_permission);
            let answer_as_message = rt
                .pending_question
                .as_ref()
                .is_some_and(|batch| batch.answer_as_message);
            let has_batch = rt
                .pending_question
                .as_ref()
                .is_some_and(|batch| batch.request_id == pending.request_id);
            if !has_batch {
                // Command Code multiplexes questions through a permission request.
                if let Some(process) = &process
                    && let Some(line) = provider.permission_line(&provider::PermissionAnswer {
                        request_id: &pending.request_id,
                        raw_id: pending.raw_id.as_ref(),
                        input: &pending.input,
                        options: &pending.options,
                        allow: !cancelled,
                        always: false,
                        selected: selected.first().map(String::as_str),
                        message: "The user declined this action.",
                        permission_suggestions: &[],
                    })
                {
                    process.send_line(line);
                }
                done = true;
                return rt
                    .reducer
                    .permission_decision(&pending.request_id, !cancelled);
            }
            if cancelled {
                rt.pending_question = None;
                if !answer_as_message && let Some(process) = &process {
                    for line in provider.question_lines(&provider::QuestionAnswer {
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
                }
                done = true;
                if answer_as_message {
                    return Vec::new();
                }
                return rt.reducer.permission_decision(&pending.request_id, false);
            }
            let allow = pending
                .options
                .iter()
                .filter(|option| selected.contains(&option.option_id))
                .all(|option| !is_reject_option(option));
            let next = match rt.pending_question.as_mut() {
                Some(batch) => {
                    let current = batch.questions[batch.index].clone();
                    let value = if current.multi_select {
                        Value::Array(
                            selected
                                .iter()
                                .cloned()
                                .map(Value::String)
                                .collect::<Vec<_>>(),
                        )
                    } else {
                        Value::String(selected.first().cloned().unwrap_or_default())
                    };
                    batch.answers.push((current.key.clone(), value));
                    if batch.index + 1 < batch.questions.len() {
                        batch.index += 1;
                        let next = &batch.questions[batch.index];
                        Some(PendingPermission {
                            request_id: pending.request_id.clone(),
                            raw_id: pending.raw_id.clone(),
                            tool_name: pending.tool_name.clone(),
                            summary: next.question.clone(),
                            input: pending.input.clone(),
                            tool_use_id: pending.tool_use_id.clone(),
                            options: next.options.clone(),
                            permission_suggestions: Vec::new(),
                            kind: PermissionKind::Question,
                            multi_select: next.multi_select,
                            header: next.header.clone(),
                            question_index: batch.index,
                            question_total: batch.questions.len(),
                        })
                    } else {
                        None
                    }
                }
                None => None,
            };
            if let Some(next) = next {
                next_pending = Some(next);
                return Vec::new();
            }
            let answers = rt
                .pending_question
                .as_mut()
                .map(|batch| std::mem::take(&mut batch.answers))
                .unwrap_or_default();
            rt.pending_question = None;
            if answer_as_message {
                async_reply = Some(async_question_reply(&answers));
                done = true;
                return Vec::new();
            }
            if let Some(process) = &process {
                for line in provider.question_lines(&provider::QuestionAnswer {
                    request_id: &pending.request_id,
                    raw_id: pending.raw_id.as_ref(),
                    input: &pending.input,
                    answers: Some(&answers),
                    session_id: thread_id.as_deref(),
                    tool_use_id: pending.tool_use_id.as_deref(),
                    via_permission,
                }) {
                    process.send_line(line);
                }
            }
            done = true;
            rt.reducer.permission_decision(&pending.request_id, allow)
        });
        self.apply_changes(model, changes);
        if let Some(next) = next_pending {
            model.permission.set(Some(next));
            return;
        }
        if done {
            model.permission.set(None);
            model.meta.update(|m| {
                if m.status == SessionStatus::WaitingPermission {
                    m.status = SessionStatus::Running;
                }
            });
        }
        if let Some(reply) = async_reply
            && !reply.trim().is_empty()
        {
            if model.meta.get_untracked().status == SessionStatus::Idle {
                self.send_message(session_id, &reply);
            } else {
                self.queue_message(session_id, &reply);
            }
        }
    }

    /// Choose a permission mode for a session. Switching to Full access asks
    /// for confirmation first; switching back to Ask applies immediately.
    pub fn request_session_permission_mode(&self, session_id: SessionId, mode: PermissionMode) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let meta = model.meta.get_untracked();
        if !model
            .permission_modes
            .with_untracked(|modes| modes.contains(&mode))
            || meta.permission_mode == mode
        {
            return;
        }
        if mode != PermissionMode::FullAccess {
            self.set_session_permission_mode(session_id, mode);
            return;
        }
        self.set_session_permission_mode(session_id, mode);
    }

    /// Apply a supported permission mode to a session. Providers that bake the
    /// mode into their process start (Claude, Codex) pick it up on the next
    /// spawn; ACP providers enforce Full access by auto-answering requests.
    pub fn set_session_permission_mode(&self, session_id: SessionId, mode: PermissionMode) {
        let Some(model) = self.session_model(session_id) else {
            return;
        };
        let meta = model.meta.get_untracked();
        if !model
            .permission_modes
            .with_untracked(|modes| modes.contains(&mode))
            || meta.permission_mode == mode
        {
            return;
        }
        model.meta.update(|m| m.permission_mode = mode);
        if mode == PermissionMode::FullAccess
            && model
                .permission
                .get_untracked()
                .is_some_and(|pending| pending.kind == PermissionKind::Approval)
        {
            self.respond_permission(session_id, PermissionDecision::AllowOnce);
        }
        self.send_permission_mode_if_needed(session_id);
        self.record_session_selection(session_id);
        self.save_state();
    }
    /// Handle a permission request: auto-allow in Full access or for
    /// always-allowed tools, otherwise surface it as a pending approval.
    pub(super) fn handle_permission_request_event(
        &self,
        session_id: SessionId,
        model: SessionModel,
        event: &AgentEvent,
    ) {
        let AgentEvent::PermissionRequest {
            request_id,
            raw_id,
            tool_name,
            input,
            description,
            tool_use_id,
            options,
            permission_suggestions,
        } = event
        else {
            return;
        };
        let permission_mode = model.meta.get_untracked().permission_mode;
        let (full_access_confirmed, tool_allowed) = self.inner.with(|i| {
            let Some(rt) = i.runtime.get(&session_id) else {
                return (false, false);
            };
            let tool_allowed = rt.allowed_tools.contains(tool_name);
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
        let full_access = permission_mode == PermissionMode::FullAccess && full_access_confirmed;
        let question = is_choice_prompt(options);
        let auto_allow = (full_access || tool_allowed) && !question;
        if auto_allow {
            let always = full_access;
            self.inner.with(|i| {
                if let Some(rt) = i.runtime.get(&session_id)
                    && let Some(process) = &rt.process
                    && let Some(line) = rt.provider.permission_line(&provider::PermissionAnswer {
                        request_id,
                        raw_id: raw_id.as_ref(),
                        input,
                        options,
                        allow: true,
                        always,
                        selected: None,
                        message: "",
                        permission_suggestions: &[],
                    })
                {
                    process.send_line(line);
                }
            });
            return;
        }
        let summary = if question {
            input
                .get("question")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| permission_summary(tool_name, input, description.as_deref()))
        } else {
            permission_summary(tool_name, input, description.as_deref())
        };
        let pending = PendingPermission {
            request_id: request_id.clone(),
            raw_id: raw_id.clone(),
            tool_name: tool_name.clone(),
            summary: summary.clone(),
            input: input.clone(),
            tool_use_id: tool_use_id.clone(),
            options: options.clone(),
            permission_suggestions: permission_suggestions.clone(),
            kind: if question {
                PermissionKind::Question
            } else {
                PermissionKind::Approval
            },
            multi_select: false,
            header: None,
            question_index: 0,
            question_total: usize::from(question),
        };
        let changes = self.apply_to_reducer(
            session_id,
            AgentEvent::PermissionRequest {
                request_id: request_id.clone(),
                raw_id: raw_id.clone(),
                tool_name: tool_name.clone(),
                input: input.clone(),
                description: description.clone(),
                tool_use_id: tool_use_id.clone(),
                options: options.clone(),
                permission_suggestions: permission_suggestions.clone(),
            },
        );
        self.apply_changes(model, changes);
        model.permission.set(Some(pending));
        model
            .meta
            .update(|m| m.status = SessionStatus::WaitingPermission);
        model.attention.set(true);
        let title = if question {
            tr("Agent question", "智能体提问")
        } else {
            tr("Approval required", "需要审批")
        };
        self.maybe_notify(
            session_id,
            &format!("agent-need-{session_id}"),
            &title,
            &format!("{tool_name} · {summary}"),
        );
    }

    /// Handle a provider question prompt (Qoder elicitation, CodeBuddy
    /// questions, Pi extension UI select/confirm).
    pub(super) fn handle_question_request_event(
        &self,
        session_id: SessionId,
        model: SessionModel,
        event: &AgentEvent,
    ) {
        let AgentEvent::QuestionRequest {
            request_id,
            raw_id,
            tool_name,
            input,
            description: _,
            tool_use_id,
            questions,
            via_permission,
            answer_as_message,
        } = event
        else {
            return;
        };
        if questions.is_empty() {
            let lines = self.inner.with(|i| {
                let rt = i.runtime.get(&session_id)?;
                let thread_id = rt
                    .reducer
                    .session_id()
                    .map(str::to_owned)
                    .or_else(|| rt.model.meta.get_untracked().session_id);
                Some(rt.provider.question_lines(&provider::QuestionAnswer {
                    request_id,
                    raw_id: raw_id.as_ref(),
                    input,
                    answers: None,
                    session_id: thread_id.as_deref(),
                    tool_use_id: tool_use_id.as_deref(),
                    via_permission: *via_permission,
                }))
            });
            if let Some(lines) = lines {
                self.inner.with(|i| {
                    if let Some(rt) = i.runtime.get(&session_id)
                        && let Some(process) = &rt.process
                    {
                        for line in lines {
                            process.send_line(line);
                        }
                    }
                });
            }
            return;
        }
        let first = &questions[0];
        let pending = PendingPermission {
            request_id: request_id.clone(),
            raw_id: raw_id.clone(),
            tool_name: tool_name.clone(),
            summary: first.question.clone(),
            input: input.clone(),
            tool_use_id: tool_use_id.clone(),
            options: first.options.clone(),
            permission_suggestions: Vec::new(),
            kind: PermissionKind::Question,
            multi_select: first.multi_select,
            header: first.header.clone(),
            question_index: 0,
            question_total: questions.len(),
        };
        self.inner.with(|i| {
            if let Some(rt) = i.runtime.get_mut(&session_id) {
                rt.pending_question = Some(PendingQuestion {
                    request_id: request_id.clone(),
                    questions: questions.clone(),
                    index: 0,
                    answers: Vec::new(),
                    via_permission: *via_permission,
                    answer_as_message: *answer_as_message,
                });
            }
        });
        if *answer_as_message {
            // Async questions are assistant messages, not a blocking tool call.
            let changes = self.apply_to_reducer(
                session_id,
                AgentEvent::TextComplete {
                    key: None,
                    text: pending.summary.clone(),
                },
            );
            self.apply_changes(model, changes);
        } else {
            let changes = self.apply_to_reducer(session_id, event.clone());
            self.apply_changes(model, changes);
        }
        model.permission.set(Some(pending));
        let affects_status = !*answer_as_message;
        if affects_status {
            model
                .meta
                .update(|m| m.status = SessionStatus::WaitingPermission);
        }
        model.attention.set(true);
        self.maybe_notify(
            session_id,
            &format!("agent-need-{session_id}"),
            &tr("Agent question", "智能体提问"),
            &format!("{tool_name} · {}", first.question),
        );
    }

    /// Handle the agent listing its permission modes and current mode.
    pub(super) fn handle_permission_modes_listed(
        &self,
        session_id: SessionId,
        model: SessionModel,
        config_id: Option<String>,
        modes: Vec<PermissionMode>,
        current: Option<PermissionMode>,
    ) -> bool {
        let available = self.inner.with(|i| {
            let rt = i.runtime.get_mut(&session_id)?;
            rt.permission_config_id = config_id;
            rt.agent_permission_modes = modes;
            rt.permission_capability_known = true;
            if current.is_some() {
                rt.reported_permission_mode = current;
            }
            if rt.pending_permission_request.is_some()
                && let Some(current) = current
            {
                rt.pending_permission_report = Some(current);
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
        let mut persisted = false;
        if let Some((available, ready, pending)) = available {
            if !available.is_empty() {
                model.permission_modes.set(available);
            }
            if ready
                && !pending
                && let Some(current) = current
            {
                persisted = self.apply_reported_permission_mode(session_id, model, current);
            }
        }
        persisted
    }

    /// Handle the agent reporting its current permission mode.
    pub(super) fn handle_permission_mode_changed(
        &self,
        session_id: SessionId,
        model: SessionModel,
        mode: Option<PermissionMode>,
    ) -> bool {
        let (ready, pending) = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return (false, false);
            };
            rt.reported_permission_mode = mode;
            if rt.pending_permission_request.is_some()
                && let Some(mode) = mode
            {
                rt.pending_permission_report = Some(mode);
            }
            (rt.session_ready, rt.pending_permission_request.is_some())
        });
        if ready
            && !pending
            && let Some(mode) = mode
        {
            return self.apply_reported_permission_mode(session_id, model, mode);
        }
        false
    }

    /// Sync the selected permission mode to the mode the agent reported.
    fn apply_reported_permission_mode(
        &self,
        session_id: SessionId,
        model: SessionModel,
        mode: PermissionMode,
    ) -> bool {
        let previous = model.meta.get_untracked().permission_mode;
        if previous == mode {
            return false;
        }
        model.meta.update(|m| m.permission_mode = mode);
        if previous == PermissionMode::FullAccess && mode != PermissionMode::FullAccess {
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
        true
    }

    /// Handle the agent accepting an in-flight permission-mode switch.
    pub(super) fn handle_permission_request_succeeded(
        &self,
        session_id: SessionId,
        model: SessionModel,
        request_id: String,
    ) -> bool {
        let outcome = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return SwitchSucceeded::Ignore;
            };
            let outcome = switch_succeeded(
                rt.pending_permission_request.as_ref(),
                rt.pending_permission_report,
                &request_id,
            );
            if !matches!(outcome, SwitchSucceeded::Ignore) {
                rt.pending_permission_request = None;
                rt.pending_permission_report = None;
                match outcome {
                    SwitchSucceeded::Applied { requested } => {
                        rt.reported_permission_mode = Some(requested);
                        if !rt.provider.defers_permission_mode_until_session() {
                            rt.spawned_permission_mode = Some(requested);
                        }
                    }
                    SwitchSucceeded::Downgraded { reported, .. } => {
                        if !rt.provider.defers_permission_mode_until_session() {
                            rt.spawned_permission_mode = Some(reported);
                        }
                    }
                    SwitchSucceeded::Ignore => {}
                }
            }
            outcome
        });
        match outcome {
            SwitchSucceeded::Ignore => false,
            SwitchSucceeded::Applied { .. } => {
                self.continue_after_permission_sync(session_id, model);
                false
            }
            SwitchSucceeded::Downgraded {
                requested,
                reported,
            } => {
                let desired = model.meta.get_untracked().permission_mode;
                let mut persisted = false;
                if desired == requested {
                    if desired != reported {
                        model.meta.update(|m| m.permission_mode = reported);
                        persisted = true;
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
                persisted
            }
        }
    }

    /// Handle the agent rejecting an in-flight permission-mode switch.
    pub(super) fn handle_permission_request_failed(
        &self,
        session_id: SessionId,
        model: SessionModel,
        request_id: String,
        message: String,
        busy: bool,
    ) -> bool {
        let outcome = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return SwitchFailed::Ignore;
            };
            if !rt.provider.defers_permission_mode_until_session() {
                let matched = rt
                    .pending_permission_request
                    .as_ref()
                    .is_some_and(|(id, _)| id == &request_id);
                if matched {
                    rt.pending_permission_request = None;
                    rt.pending_permission_report = None;
                }
                return if matched {
                    SwitchFailed::LiveRejected
                } else {
                    SwitchFailed::Ignore
                };
            }
            let report = rt.pending_permission_report;
            let default = rt.provider.default_permission_mode();
            let default_supported = rt
                .model
                .permission_modes
                .with_untracked(|modes| modes.contains(&default));
            let outcome = fail_switch(FailedSwitch {
                pending: rt
                    .pending_permission_request
                    .as_ref()
                    .map(|(id, mode)| (id.as_str(), *mode)),
                report,
                reported: rt.reported_permission_mode,
                desired: rt.model.meta.get_untracked().permission_mode,
                busy,
                default_mode: default,
                default_supported,
                request_id: &request_id,
            });
            if !matches!(outcome, SwitchFailed::Ignore) {
                rt.pending_permission_request = None;
                rt.pending_permission_report = None;
                rt.permission_retry_on_idle = matches!(outcome, SwitchFailed::Busy);
                if let Some(reported) = report {
                    rt.reported_permission_mode = Some(reported);
                }
                if let SwitchFailed::RolledBack { fallback } = outcome {
                    rt.model.meta.update(|m| m.permission_mode = fallback);
                }
            }
            outcome
        });
        let mut persisted = false;
        match outcome {
            SwitchFailed::Ignore | SwitchFailed::Cleared | SwitchFailed::Busy => {}
            SwitchFailed::LiveRejected => {
                if model.meta.get_untracked().status == SessionStatus::Idle {
                    self.ensure_process(session_id);
                }
                self.flush_pending_texts(session_id, model);
                self.drain_queued(session_id);
            }
            SwitchFailed::Retry => {
                self.continue_after_permission_sync(session_id, model);
            }
            SwitchFailed::RolledBack { .. } => {
                persisted = true;
                self.push_notice(session_id, model, message, NoticeTone::Warning);
                self.continue_after_permission_sync(session_id, model);
            }
        }
        persisted
    }

    /// After the session handshake, fall back to Ask when the agent cannot
    /// honor the selected permission mode. Returns whether metadata changed.
    pub(super) fn finish_session_start_permission(
        &self,
        session_id: SessionId,
        model: SessionModel,
    ) -> bool {
        let fallback = self.inner.with(|i| {
            let Some(rt) = i.runtime.get_mut(&session_id) else {
                return false;
            };
            if !rt.provider.defers_permission_mode_until_session() {
                return false;
            }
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
                    .filter(|mode| matches!(mode, PermissionMode::Ask | PermissionMode::FullAccess))
                    .collect();
                rt.model.permission_modes.set(baseline.clone());
                baseline.contains(&desired)
            };
            if !supported {
                rt.model
                    .meta
                    .update(|m| m.permission_mode = PermissionMode::Ask);
                return true;
            }
            false
        });
        if fallback {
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
        fallback
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choice_prompts_are_detected_by_allow_once_only_options() {
        use crate::agent::events::PermissionOption;
        let option = |id: &str, kind: &str| PermissionOption {
            option_id: id.to_owned(),
            name: id.to_owned(),
            kind: kind.to_owned(),
            description: None,
        };
        assert!(is_choice_prompt(&[
            option("option_0", "allow_once"),
            option("option_1", "allow_once"),
        ]));
        assert!(!is_choice_prompt(&[
            option("allow_once", "allow_once"),
            option("allow_always", "allow_always"),
            option("reject_once", "reject_once"),
        ]));
        assert!(!is_choice_prompt(&[]));
    }

    #[test]
    fn succeeded_switch_only_reacts_to_matching_request() {
        use PermissionMode::{Ask, FullAccess};
        let pending = ("req".to_owned(), FullAccess);
        assert_eq!(switch_succeeded(None, None, "req"), SwitchSucceeded::Ignore);
        assert_eq!(
            switch_succeeded(Some(&pending), None, "other"),
            SwitchSucceeded::Ignore
        );
        assert_eq!(
            switch_succeeded(Some(&pending), None, "req"),
            SwitchSucceeded::Applied {
                requested: FullAccess
            }
        );
        assert_eq!(
            switch_succeeded(Some(&pending), Some(FullAccess), "req"),
            SwitchSucceeded::Applied {
                requested: FullAccess
            }
        );
        assert_eq!(
            switch_succeeded(Some(&pending), Some(Ask), "req"),
            SwitchSucceeded::Downgraded {
                requested: FullAccess,
                reported: Ask
            }
        );
    }

    fn failed_switch(
        pending: Option<(&'static str, PermissionMode)>,
        report: Option<PermissionMode>,
        reported: Option<PermissionMode>,
        desired: PermissionMode,
        busy: bool,
        default_supported: bool,
    ) -> SwitchFailed {
        fail_switch(FailedSwitch {
            pending,
            report,
            reported,
            desired,
            busy,
            default_mode: PermissionMode::AcceptEdits,
            default_supported,
            request_id: "req",
        })
    }

    #[test]
    fn failed_switch_ignores_unknown_request() {
        use PermissionMode::FullAccess;
        assert_eq!(
            failed_switch(None, None, None, FullAccess, false, true),
            SwitchFailed::Ignore
        );
        assert_eq!(
            failed_switch(
                Some(("other", FullAccess)),
                None,
                None,
                FullAccess,
                false,
                true
            ),
            SwitchFailed::Ignore
        );
    }

    #[test]
    fn failed_switch_retries_busy_or_changed_desired() {
        use PermissionMode::{Ask, FullAccess};
        assert_eq!(
            failed_switch(Some(("req", FullAccess)), None, None, Ask, true, true),
            SwitchFailed::Busy
        );
        assert_eq!(
            failed_switch(Some(("req", FullAccess)), None, None, Ask, false, true),
            SwitchFailed::Retry
        );
        // Busy takes precedence even when the desired mode also changed.
        assert_eq!(
            failed_switch(Some(("req", FullAccess)), None, None, Ask, true, true),
            SwitchFailed::Busy
        );
    }

    #[test]
    fn failed_switch_rolls_back_to_report_or_supported_default() {
        use PermissionMode::{AcceptEdits, Ask, Auto, FullAccess};
        assert_eq!(
            failed_switch(
                Some(("req", FullAccess)),
                Some(Ask),
                Some(Auto),
                FullAccess,
                false,
                true
            ),
            SwitchFailed::RolledBack { fallback: Ask }
        );
        assert_eq!(
            failed_switch(
                Some(("req", FullAccess)),
                None,
                Some(Auto),
                FullAccess,
                false,
                true
            ),
            SwitchFailed::RolledBack { fallback: Auto }
        );
        assert_eq!(
            failed_switch(
                Some(("req", FullAccess)),
                None,
                None,
                FullAccess,
                false,
                true
            ),
            SwitchFailed::RolledBack {
                fallback: AcceptEdits
            }
        );
        assert_eq!(
            failed_switch(
                Some(("req", FullAccess)),
                None,
                None,
                FullAccess,
                false,
                false
            ),
            SwitchFailed::RolledBack { fallback: Ask }
        );
        assert_eq!(
            failed_switch(
                Some(("req", AcceptEdits)),
                None,
                None,
                AcceptEdits,
                false,
                true
            ),
            SwitchFailed::Cleared
        );
    }

    #[test]
    fn session_permission_suggestions_map_to_neutral_mode() {
        let claude = crate::agent::provider::provider(crate::agent::provider::ProviderKind::Claude);
        assert_eq!(
            suggested_session_mode(
                claude,
                &[
                    serde_json::json!({"type": "setMode", "mode": "acceptEdits", "destination": "session"})
                ]
            ),
            Some(PermissionMode::AcceptEdits)
        );
        assert_eq!(
            suggested_session_mode(
                claude,
                &[
                    serde_json::json!({"type": "setMode", "mode": "acceptEdits", "destination": "userSettings"})
                ]
            ),
            None
        );
        assert_eq!(
            suggested_session_mode(
                claude,
                &[serde_json::json!({"type": "addRules", "behavior": "allow"})]
            ),
            None
        );
        assert_eq!(
            suggested_session_mode(
                claude,
                &[serde_json::json!({"type": "setMode", "mode": "auto", "destination": "session"})]
            ),
            Some(PermissionMode::Auto)
        );
    }
}
